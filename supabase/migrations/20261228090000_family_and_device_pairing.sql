-- Kindora P2.B (ADR-0019): aile modeli ve güvenli cihaz eşleştirme.
--
-- Güven sınırı:
--   * Ebeveyn: Supabase Auth oturumu + e-posta doğrulaması + ETKİN aile üyeliği.
--     Oturum açmış olmak tek başına hiçbir aileye ya da cihaza yetki vermez.
--   * Cihaz: Supabase oturumu YOKTUR. Her istek cihazın özel anahtarıyla
--     imzalıdır; imzayı `functions/device` doğrular ve `device_api_*`
--     işlevlerini service_role ile çağırır. RLS cihaz kimlik doğrulaması değildir.
--   * Yetkili her değişiklik bu dosyadaki SECURITY DEFINER işlevlerinden geçer;
--     istemcilerin bu tablolara doğrudan yazma izni yoktur (çocuk profili hariç).
--   * `private` şeması API'ye açılmaz.

create extension if not exists pgcrypto with schema extensions;

create schema if not exists private;
revoke all on schema private from public, anon, authenticated;
grant usage on schema private to authenticated, service_role;

-- Yeni nesneler API rollerine kendiliğinden açılmasın (yetki aşağıda tek tek).
alter default privileges in schema public revoke all on tables from anon, authenticated;
alter default privileges in schema public revoke all on sequences from anon, authenticated;
alter default privileges revoke execute on functions from public;
alter default privileges in schema public revoke execute on functions from anon, authenticated;

-- ── Ortak denetimler ────────────────────────────────────────────────────────

-- Görünen adlar: 1–60 karakter, kenar boşluğu ve denetim karakteri yok.
create function private.is_display_name(p text) returns boolean
language sql immutable set search_path = '' as $$
  select p is not null
     and char_length(p) between 1 and 60
     and p = btrim(p)
     and p !~ '[[:cntrl:]]';
$$;

-- ── Tablolar ────────────────────────────────────────────────────────────────

create table public.profiles (
  id uuid primary key references auth.users (id) on delete cascade,
  display_name text not null default 'Ebeveyn' check (private.is_display_name(display_name)),
  created_at timestamptz not null default now()
);

create table public.families (
  id uuid primary key default gen_random_uuid(),
  name text not null check (private.is_display_name(name)),
  created_by uuid references public.profiles (id) on delete set null,
  created_at timestamptz not null default now()
);

create table public.family_members (
  family_id uuid not null references public.families (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  role text not null check (role in ('owner', 'parent')),
  status text not null default 'active' check (status in ('active', 'removed')),
  created_at timestamptz not null default now(),
  primary key (family_id, user_id)
);
create index family_members_user_idx on public.family_members (user_id) where status = 'active';

create table public.children (
  id uuid primary key default gen_random_uuid(),
  family_id uuid not null references public.families (id) on delete cascade,
  display_name text not null check (private.is_display_name(display_name)),
  created_at timestamptz not null default now(),
  -- Cihaz ile çocuğun AYNI ailede olması bileşik yabancı anahtarla zorlanır.
  unique (id, family_id)
);
create index children_family_idx on public.children (family_id);

create table public.devices (
  id uuid primary key default gen_random_uuid(),
  family_id uuid not null references public.families (id) on delete cascade,
  child_id uuid not null,
  name text not null check (private.is_display_name(name)),
  platform text not null check (platform in ('windows', 'dev')),
  agent_version text not null default '' check (char_length(agent_version) <= 32),
  -- Yaşam döngüsü: active → revoked (geri dönüş yok; yeniden eşleştirme yeni kayıttır).
  status text not null default 'active' check (status in ('active', 'revoked')),
  paired_by uuid references public.profiles (id) on delete set null,
  paired_at timestamptz not null default now(),
  last_seen_at timestamptz,
  revoked_at timestamptz,
  revoked_by uuid references public.profiles (id) on delete set null,
  foreign key (child_id, family_id) references public.children (id, family_id),
  unique (id, family_id),
  check ((status = 'revoked') = (revoked_at is not null))
);
create index devices_family_idx on public.devices (family_id);
create index devices_child_idx on public.devices (child_id, family_id);

-- Cihazın AÇIK anahtarı. Özel anahtar cihazdan hiç çıkmaz; sunucuda sır yoktur.
create table public.device_credentials (
  id uuid primary key default gen_random_uuid(),
  device_id uuid not null references public.devices (id) on delete cascade,
  algorithm text not null default 'ES256' check (algorithm = 'ES256'),
  public_key text not null check (public_key ~ '^[A-Za-z0-9_-]{87}$'),
  key_thumbprint text not null unique check (key_thumbprint ~ '^[A-Za-z0-9_-]{43}$'),
  created_at timestamptz not null default now(),
  revoked_at timestamptz
);
create unique index device_credentials_one_active_idx
  on public.device_credentials (device_id) where revoked_at is null;

create table public.device_pairing_requests (
  id uuid primary key default gen_random_uuid(),
  -- pending  : cihaz kod gösteriyor, hiçbir aileye bağlı değil
  -- claimed  : bir ebeveyn kodu kullandı; kod TÜKENDİ, onay bekleniyor
  -- approved : cihaz aileye eklendi (son durum)
  -- rejected / cancelled / expired : son durumlar; hiçbiri geri dönmez
  status text not null default 'pending'
    check (status in ('pending', 'claimed', 'approved', 'rejected', 'cancelled', 'expired')),
  -- Kodun yalnız özeti saklanır; kod kullanılınca ya da istek kapanınca silinir.
  code_hash text unique,
  public_key text not null check (public_key ~ '^[A-Za-z0-9_-]{87}$'),
  key_thumbprint text not null unique check (key_thumbprint ~ '^[A-Za-z0-9_-]{43}$'),
  -- Ebeveynin çocuk ekranındakiyle karşılaştırdığı, anahtardan türeyen denetim sayısı.
  check_number text not null check (check_number ~ '^[0-9]{6}$'),
  device_name text not null check (private.is_display_name(device_name)),
  platform text not null check (platform in ('windows', 'dev')),
  agent_version text not null default '' check (char_length(agent_version) <= 32),
  family_id uuid references public.families (id) on delete cascade,
  claimed_by uuid references public.profiles (id) on delete set null,
  device_id uuid references public.devices (id) on delete cascade,
  created_at timestamptz not null default now(),
  expires_at timestamptz not null,
  decided_at timestamptz,
  check ((code_hash is not null) = (status = 'pending')),
  check ((status = 'approved') = (device_id is not null)),
  check (status not in ('claimed', 'approved', 'rejected') or family_id is not null)
);
create index device_pairing_requests_family_idx on public.device_pairing_requests (family_id);
create index device_pairing_requests_open_idx
  on public.device_pairing_requests (expires_at) where status in ('pending', 'claimed');

-- Cihazlara atanan politika SÜRÜMLERİ. P2.B'de yalnız veri modelidir: istemci
-- yazma yolu yoktur, cihaz atanan sürümü öğrenir ama UYGULAMAZ (ADR-0018 kapısı).
create table public.device_policy_assignments (
  id uuid primary key default gen_random_uuid(),
  device_id uuid not null,
  family_id uuid not null,
  version integer not null check (version >= 1),
  rules jsonb not null
    check (jsonb_typeof(rules) = 'object' and octet_length(rules::text) <= 4096),
  assigned_by uuid references public.profiles (id) on delete set null,
  assigned_at timestamptz not null default now(),
  superseded_at timestamptz,
  foreign key (device_id, family_id) references public.devices (id, family_id) on delete cascade,
  unique (device_id, version)
);
create unique index device_policy_assignments_current_idx
  on public.device_policy_assignments (device_id) where superseded_at is null;

-- Denetim kaydı: yalnız sunucu işlevleri ekler; güncellenemez. Ad, e-posta veya
-- kod içermez.
create table public.audit_events (
  id bigint generated always as identity primary key,
  family_id uuid not null references public.families (id) on delete cascade,
  actor_type text not null check (actor_type in ('parent', 'device')),
  actor_id uuid,
  action text not null check (action ~ '^[a-z_]{3,48}$'),
  target_id uuid,
  at timestamptz not null default now()
);
create index audit_events_family_idx on public.audit_events (family_id, at desc);

-- Kullanılmış istek numaraları (yeniden oynatma koruması).
create table private.device_nonces (
  key_thumbprint text not null,
  nonce text not null,
  seen_at timestamptz not null default now(),
  primary key (key_thumbprint, nonce)
);
create index device_nonces_seen_idx on private.device_nonces (seen_at);

-- Hız sınırı olayları. `subject`: kullanıcı kimliği ya da ağ adresinin özeti.
create table private.rate_events (
  id bigint generated always as identity primary key,
  bucket text not null,
  subject text not null,
  at timestamptz not null default now()
);
create index rate_events_idx on private.rate_events (bucket, subject, at);

-- ── Yardımcılar ─────────────────────────────────────────────────────────────

-- Doğrulanmış ebeveynin kimliği; aksi hâlde null. Anonim ya da e-postası
-- doğrulanmamış hesap ebeveyn sayılmaz.
create function private.current_parent() returns uuid
language sql stable security definer set search_path = '' as $$
  select u.id from auth.users u
   where u.id = (select auth.uid())
     and u.email_confirmed_at is not null
     and not coalesce(u.is_anonymous, false);
$$;

create function private.is_family_parent(p_family uuid) returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (
    select 1 from public.family_members m
     where m.family_id = p_family
       and m.user_id = private.current_parent()
       and m.status = 'active');
$$;

create function private.audit(p_family uuid, p_actor_type text, p_actor uuid, p_action text, p_target uuid)
returns void language sql security definer set search_path = '' as $$
  insert into public.audit_events (family_id, actor_type, actor_id, action, target_id)
  values (p_family, p_actor_type, p_actor, p_action, p_target);
$$;

-- Penceredeki olay sayısı sınırın altındaysa olayı yazar ve true döner. Aynı
-- özne için sıraya sokulur: eşzamanlı istekler sınırı aşamaz.
create function private.take_rate(p_bucket text, p_subject text, p_max integer, p_window interval)
returns boolean language plpgsql security definer set search_path = '' as $$
begin
  perform pg_advisory_xact_lock(hashtextextended(p_bucket || ':' || p_subject, 0));
  delete from private.rate_events where at < now() - interval '1 day';
  if (select count(*) from private.rate_events
       where bucket = p_bucket and subject = p_subject and at > now() - p_window) >= p_max then
    return false;
  end if;
  insert into private.rate_events (bucket, subject) values (p_bucket, p_subject);
  return true;
end $$;

-- Süresi dolan istekleri kapatır (kod özeti de silinir).
create function private.expire_pairings() returns void
language sql security definer set search_path = '' as $$
  update public.device_pairing_requests
     set status = 'expired', code_hash = null, decided_at = now()
   where status in ('pending', 'claimed') and expires_at <= now();
$$;

create function private.code_hash(p_code text) returns text
language sql immutable set search_path = '' as $$
  select encode(extensions.digest('kindora-pairing-v1:' || p_code, 'sha256'), 'hex');
$$;

-- 8 karakter × 5 bit = 40 bit. Karıştırılan harfler (0/O, 1/I) alfabede yok.
create function private.new_pairing_code() returns text
language sql volatile set search_path = '' as $$
  select string_agg(substr('23456789ABCDEFGHJKLMNPQRSTUVWXYZ', (get_byte(b, i) & 31) + 1, 1), '')
    from (select extensions.gen_random_bytes(8) as b) r, generate_series(0, 7) as i;
$$;

-- Yeni Auth kullanıcısı → profil. Görünen ad kullanıcı girdisidir: kırpılır,
-- uygun değilse yok sayılır; hesap açılışını engellemez.
create function private.on_auth_user_created() returns trigger
language plpgsql security definer set search_path = '' as $$
declare
  v_name text := btrim(left(regexp_replace(
    coalesce(new.raw_user_meta_data ->> 'display_name', ''), '[[:cntrl:]]', '', 'g'), 60));
begin
  insert into public.profiles (id, display_name)
  values (new.id, case when private.is_display_name(v_name) then v_name else 'Ebeveyn' end);
  return new;
end $$;
create trigger on_auth_user_created after insert on auth.users
  for each row execute function private.on_auth_user_created();

-- ── Row Level Security ──────────────────────────────────────────────────────

alter table public.profiles enable row level security;
alter table public.families enable row level security;
alter table public.family_members enable row level security;
alter table public.children enable row level security;
alter table public.devices enable row level security;
alter table public.device_credentials enable row level security;
alter table public.device_pairing_requests enable row level security;
alter table public.device_policy_assignments enable row level security;
alter table public.audit_events enable row level security;
alter table private.device_nonces enable row level security;
alter table private.rate_events enable row level security;

create policy profiles_select on public.profiles for select to authenticated
  using (id = (select private.current_parent()));
create policy profiles_update on public.profiles for update to authenticated
  using (id = (select private.current_parent()))
  with check (id = (select private.current_parent()));

create policy families_select on public.families for select to authenticated
  using (private.is_family_parent(id));
create policy family_members_select on public.family_members for select to authenticated
  using (private.is_family_parent(family_id));

create policy children_select on public.children for select to authenticated
  using (private.is_family_parent(family_id));
create policy children_insert on public.children for insert to authenticated
  with check (private.is_family_parent(family_id));
create policy children_update on public.children for update to authenticated
  using (private.is_family_parent(family_id))
  with check (private.is_family_parent(family_id));

create policy devices_select on public.devices for select to authenticated
  using (private.is_family_parent(family_id));
create policy pairing_select on public.device_pairing_requests for select to authenticated
  using (family_id is not null and private.is_family_parent(family_id));
create policy assignments_select on public.device_policy_assignments for select to authenticated
  using (private.is_family_parent(family_id));
create policy audit_select on public.audit_events for select to authenticated
  using (private.is_family_parent(family_id));
-- device_credentials ve private.*: politika YOK → istemciler hiçbir satır göremez.

revoke all on all tables in schema public from anon, authenticated;
grant select, update (display_name) on public.profiles to authenticated;
grant select on public.families, public.family_members, public.devices,
  public.device_policy_assignments, public.audit_events to authenticated;
grant select, insert (family_id, display_name), update (display_name)
  on public.children to authenticated;
-- Kod özeti ve anahtar bilgisi ebeveyne de verilmez.
grant select (id, status, check_number, device_name, platform, agent_version, family_id,
  device_id, created_at, expires_at, decided_at)
  on public.device_pairing_requests to authenticated;

-- ── Ebeveyn işlevleri (oturum + üyelik denetimi) ────────────────────────────
--
-- Beklenen retler HATA FIRLATMAZ, `{ok:false, error}` döner: fırlatılan hata
-- işlemi geri alır ve hız sınırı kaydı da kaybolurdu.

create function private.deny(p_code text) returns jsonb
language sql immutable set search_path = '' as $$
  select jsonb_build_object('ok', false, 'error', p_code);
$$;

create function public.create_family(p_name text) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_family uuid;
begin
  if v_user is null then return private.deny('not_verified_parent'); end if;
  if not private.is_display_name(p_name) then return private.deny('invalid_name'); end if;
  perform 1 from public.profiles where id = v_user for update;
  if (select count(*) from public.family_members
       where user_id = v_user and status = 'active') >= 3 then
    return private.deny('family_limit');
  end if;
  insert into public.families (name, created_by) values (p_name, v_user) returning id into v_family;
  insert into public.family_members (family_id, user_id, role) values (v_family, v_user, 'owner');
  perform private.audit(v_family, 'parent', v_user, 'family_created', v_family);
  return jsonb_build_object('ok', true, 'family_id', v_family);
end $$;

-- Ebeveyn, çocuk ekranındaki kodu girer. Kod burada TÜKENİR: ikinci kullanım,
-- süresi dolmuş, iptal edilmiş ve hiç var olmamış kod aynı yanıtı alır.
create function public.claim_pairing_code(p_family_id uuid, p_code text) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_code text := upper(regexp_replace(coalesce(left(p_code, 32), ''), '[[:space:]-]', '', 'g'));
  v_req public.device_pairing_requests;
begin
  if v_user is null or not private.is_family_parent(p_family_id) then
    return private.deny('not_authorized');
  end if;
  -- Başarılı denemeler de sayılır: 15 dakikada en çok 10 kod.
  if not private.take_rate('claim', v_user::text, 10, interval '15 minutes') then
    return private.deny('rate_limited');
  end if;
  perform private.expire_pairings();
  update public.device_pairing_requests
     set status = 'claimed', code_hash = null, family_id = p_family_id, claimed_by = v_user
   where code_hash = private.code_hash(v_code) and status = 'pending' and expires_at > now()
   returning * into v_req;
  if not found then return private.deny('invalid_code'); end if;
  perform private.audit(p_family_id, 'parent', v_user, 'pairing_claimed', v_req.id);
  return jsonb_build_object('ok', true, 'request_id', v_req.id, 'device_name', v_req.device_name,
    'platform', v_req.platform, 'check_number', v_req.check_number, 'expires_at', v_req.expires_at);
end $$;

create function public.approve_pairing(p_request_id uuid, p_child_id uuid, p_device_name text)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_req public.device_pairing_requests;
  v_device uuid;
begin
  if v_user is null then return private.deny('not_authorized'); end if;
  if not private.is_display_name(p_device_name) then return private.deny('invalid_name'); end if;
  perform private.expire_pairings();
  select * into v_req from public.device_pairing_requests where id = p_request_id for update;
  -- Başka ailenin isteği ile var olmayan istek ayırt edilmez.
  if not found or v_req.family_id is null or not private.is_family_parent(v_req.family_id) then
    return private.deny('not_authorized');
  end if;
  if v_req.status <> 'claimed' or v_req.expires_at <= now() then
    return private.deny('pairing_closed');
  end if;
  if not exists (select 1 from public.children
                  where id = p_child_id and family_id = v_req.family_id) then
    return private.deny('child_not_found');
  end if;
  insert into public.devices (family_id, child_id, name, platform, agent_version, paired_by)
  values (v_req.family_id, p_child_id, p_device_name, v_req.platform, v_req.agent_version, v_user)
  returning id into v_device;
  insert into public.device_credentials (device_id, public_key, key_thumbprint)
  values (v_device, v_req.public_key, v_req.key_thumbprint);
  update public.device_pairing_requests
     set status = 'approved', device_id = v_device, decided_at = now() where id = v_req.id;
  perform private.audit(v_req.family_id, 'parent', v_user, 'device_paired', v_device);
  return jsonb_build_object('ok', true, 'device_id', v_device);
end $$;

create function public.reject_pairing(p_request_id uuid) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_req public.device_pairing_requests;
begin
  select * into v_req from public.device_pairing_requests where id = p_request_id for update;
  if v_user is null or not found or v_req.family_id is null
     or not private.is_family_parent(v_req.family_id) then
    return private.deny('not_authorized');
  end if;
  if v_req.status <> 'claimed' then return private.deny('pairing_closed'); end if;
  update public.device_pairing_requests
     set status = 'rejected', decided_at = now() where id = v_req.id;
  perform private.audit(v_req.family_id, 'parent', v_user, 'pairing_rejected', v_req.id);
  return jsonb_build_object('ok', true);
end $$;

-- Eşleştirmeyi kaldırır: cihazın anahtarı o anda geçersizleşir. Başka aileye
-- aktarım yalnız bu adımdan SONRA, yeni anahtarla yeni eşleştirmedir.
create function public.revoke_device(p_device_id uuid) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_dev public.devices;
begin
  select * into v_dev from public.devices where id = p_device_id for update;
  if v_user is null or not found or not private.is_family_parent(v_dev.family_id) then
    return private.deny('not_authorized');
  end if;
  if v_dev.status = 'revoked' then return private.deny('already_revoked'); end if;
  update public.devices
     set status = 'revoked', revoked_at = now(), revoked_by = v_user where id = v_dev.id;
  update public.device_credentials set revoked_at = now()
   where device_id = v_dev.id and revoked_at is null;
  perform private.audit(v_dev.family_id, 'parent', v_user, 'device_revoked', v_dev.id);
  return jsonb_build_object('ok', true);
end $$;

-- ── Cihaz işlevleri (yalnız service_role; çağıran imzayı DOĞRULAMIŞTIR) ─────

-- Parmak izine ait açık anahtar: imza doğrulaması için.
create function public.device_api_key(p_thumbprint text) returns text
language sql stable security definer set search_path = '' as $$
  select public_key from public.device_credentials where key_thumbprint = p_thumbprint
  union all
  select public_key from public.device_pairing_requests where key_thumbprint = p_thumbprint
  limit 1;
$$;

-- İstek numarası ilk kez mi görülüyor? Sunucu ±5 dakika dışındaki imzaları
-- zaten reddeder; kayıtlar bunun üstünde tutulur.
create function private.use_nonce(p_thumbprint text, p_nonce text) returns boolean
language plpgsql security definer set search_path = '' as $$
begin
  delete from private.device_nonces where seen_at < now() - interval '15 minutes';
  insert into private.device_nonces (key_thumbprint, nonce) values (p_thumbprint, p_nonce)
  on conflict do nothing;
  return found;
end $$;

create function public.device_api_pairing_start(
  p_thumbprint text, p_nonce text, p_public_key text, p_check_number text,
  p_device_name text, p_platform text, p_agent_version text, p_ip_hash text)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  v_code text := private.new_pairing_code();
  v_id uuid;
  v_expires timestamptz := now() + interval '10 minutes';
begin
  if not private.use_nonce(p_thumbprint, p_nonce) then return private.deny('replayed'); end if;
  if not private.take_rate('pairing_start', p_ip_hash, 20, interval '1 hour') then
    return private.deny('rate_limited');
  end if;
  perform private.expire_pairings();
  -- Bir aileye hiç bağlanmamış eski istekler saklanmaz.
  delete from public.device_pairing_requests
   where family_id is null and created_at < now() - interval '7 days';
  -- Her eşleştirme YENİ anahtar ister: kullanılmış anahtar yeniden eşleştirilemez.
  if public.device_api_key(p_thumbprint) is not null then return private.deny('key_reused'); end if;
  insert into public.device_pairing_requests
    (code_hash, public_key, key_thumbprint, check_number, device_name, platform, agent_version, expires_at)
  values (private.code_hash(v_code), p_public_key, p_thumbprint, p_check_number, p_device_name,
    p_platform, p_agent_version, v_expires)
  returning id into v_id;
  return jsonb_build_object('ok', true, 'pairing_id', v_id, 'code', v_code,
    'expires_in_secs', extract(epoch from v_expires - now())::int);
end $$;

create function public.device_api_pairing_status(p_thumbprint text, p_nonce text, p_pairing_id uuid)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  v_req public.device_pairing_requests;
  v_out jsonb;
begin
  if not private.use_nonce(p_thumbprint, p_nonce) then return private.deny('replayed'); end if;
  perform private.expire_pairings();
  select * into v_req from public.device_pairing_requests
   where id = p_pairing_id and key_thumbprint = p_thumbprint;
  if not found then return private.deny('unknown_pairing'); end if;
  v_out := jsonb_build_object('ok', true, 'status', v_req.status,
    'expires_in_secs', greatest(0, extract(epoch from v_req.expires_at - now())::int));
  if v_req.status = 'approved' then
    select v_out || jsonb_build_object('device_id', d.id, 'device_name', d.name,
             'family_name', f.name, 'child_name', c.display_name)
      into v_out
      from public.devices d
      join public.families f on f.id = d.family_id
      join public.children c on c.id = d.child_id
     where d.id = v_req.device_id;
  end if;
  return v_out;
end $$;

create function public.device_api_pairing_cancel(p_thumbprint text, p_nonce text, p_pairing_id uuid)
returns jsonb language plpgsql security definer set search_path = '' as $$
begin
  if not private.use_nonce(p_thumbprint, p_nonce) then return private.deny('replayed'); end if;
  update public.device_pairing_requests
     set status = 'cancelled', code_hash = null, decided_at = now()
   where id = p_pairing_id and key_thumbprint = p_thumbprint and status in ('pending', 'claimed');
  if not found then return private.deny('pairing_closed'); end if;
  return jsonb_build_object('ok', true);
end $$;

-- Eşitleme: görülme zamanını yazar, atanmış politika SÜRÜMÜNÜ bildirir.
create function public.device_api_sync(p_thumbprint text, p_nonce text, p_agent_version text)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  v_cred public.device_credentials;
  v_dev public.devices;
begin
  if not private.use_nonce(p_thumbprint, p_nonce) then return private.deny('replayed'); end if;
  select * into v_cred from public.device_credentials where key_thumbprint = p_thumbprint;
  if not found then return private.deny('unknown_device'); end if;
  select * into v_dev from public.devices where id = v_cred.device_id for update;
  if v_cred.revoked_at is not null or v_dev.status <> 'active' then
    return private.deny('device_revoked');
  end if;
  if v_dev.last_seen_at is null then
    perform private.audit(v_dev.family_id, 'device', v_dev.id, 'device_first_sync', v_dev.id);
  end if;
  update public.devices set last_seen_at = now(), agent_version = p_agent_version where id = v_dev.id;
  return jsonb_build_object('ok', true, 'device_id', v_dev.id, 'device_name', v_dev.name,
    'policy_version', coalesce((select version from public.device_policy_assignments
      where device_id = v_dev.id and superseded_at is null), 0));
end $$;

-- ── İşlev yetkileri: önce hepsi kapatılır, sonra tek tek açılır ─────────────

revoke execute on all functions in schema public from public, anon, authenticated;
revoke execute on all functions in schema private from public, anon, authenticated;

-- RLS politikaları ve CHECK kısıtları çağıranın rolüyle çalışır.
grant execute on function private.current_parent(), private.is_family_parent(uuid),
  private.is_display_name(text) to authenticated;
grant execute on function private.is_display_name(text) to service_role;

grant execute on function public.create_family(text), public.claim_pairing_code(uuid, text),
  public.approve_pairing(uuid, uuid, text), public.reject_pairing(uuid),
  public.revoke_device(uuid) to authenticated;

grant execute on function public.device_api_key(text),
  public.device_api_pairing_start(text, text, text, text, text, text, text, text),
  public.device_api_pairing_status(text, text, uuid),
  public.device_api_pairing_cancel(text, text, uuid),
  public.device_api_sync(text, text, text) to service_role;
