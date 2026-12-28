-- Kindora P2.C (ADR-0020): güvenli ilk sahiplenme ve sahiplik kurtarma.
--
-- Sahiplik için ÜÇ kanıt birlikte gerekir:
--   1. doğrulanmış ebeveyn hesabı + aile üyeliği (kodu kullanan hesap),
--   2. yalnız o hesaba gösterilen, o isteğe bağlı tek kullanımlık ONAY ANAHTARI,
--   3. anahtarın cihazda yönetici izniyle girilip cihaz imzasıyla gelmesi.
-- Kod / QR, yönetici izni ya da hesap tek başına sahiplik vermez.
--
-- Kurtarma cihazı kimseye DEVRETMEZ: yalnız eski bağı kapatır. Yeni aile her
-- zaman yeni anahtarla, yukarıdaki üç kanıtla baştan başlar.

-- ── Şema ────────────────────────────────────────────────────────────────────

alter table public.devices
  add column ownership_confirmed_at timestamptz,
  -- Kodu isteyen Windows hesabının türü (agent'ın bildirimi).
  add column account_kind text check (account_kind in ('standard', 'dev'));

alter table public.device_pairing_requests
  add column approval_hash text,
  add column approval_failures integer not null default 0,
  add column locally_approved_at timestamptz,
  add column account_kind text check (account_kind in ('standard', 'dev')),
  add constraint approved_needs_local_approval
    check (status <> 'approved' or locally_approved_at is not null) not valid;
grant select (locally_approved_at) on public.device_pairing_requests to authenticated;

alter table public.audit_events drop constraint audit_events_actor_type_check;
alter table public.audit_events add constraint audit_events_actor_type_check
  check (actor_type in ('parent', 'device', 'recovery'));

-- Cihaz başına kurtarma anahtarının özeti. Anahtar ebeveyne bir kez gösterilir.
create table private.device_recovery_keys (
  device_id uuid primary key references public.devices (id) on delete cascade,
  key_hash text not null,
  created_at timestamptz not null default now()
);

create table private.recovery_requests (
  id uuid primary key default gen_random_uuid(),
  device_id uuid not null references public.devices (id) on delete cascade,
  key_thumbprint text not null,
  check_number text not null check (check_number ~ '^[0-9]{6}$'),
  -- pending   : cihaz kurtarma kodu gösteriyor
  -- claimed   : doğrulanmış bir hesap kodu kullandı; cihazda onay bekleniyor
  -- reviewing : cihazda yönetici izniyle onaylandı; kanıt / karar bekleniyor
  -- released  : eski bağ kapatıldı; denied / cancelled / expired: bağ DEĞİŞMEDİ
  status text not null default 'pending' check (status in
    ('pending', 'claimed', 'reviewing', 'released', 'denied', 'cancelled', 'expired')),
  code_hash text unique,
  approval_hash text,
  approval_failures integer not null default 0,
  key_failures integer not null default 0,
  account_kind text,
  requested_by uuid references public.profiles (id) on delete set null,
  objected_at timestamptz,
  decidable_at timestamptz,
  created_at timestamptz not null default now(),
  expires_at timestamptz not null,
  decided_at timestamptz,
  check ((code_hash is not null) = (status = 'pending')),
  check (status <> 'reviewing' or decidable_at is not null)
);
create unique index recovery_requests_one_open_idx on private.recovery_requests (device_id)
  where status in ('pending', 'claimed', 'reviewing');
create index recovery_requests_user_idx on private.recovery_requests (requested_by);

-- Kurtarma kararı verebilen kişiler. BOŞTUR ve istemciden doldurulamaz: destek
-- süreci tanımlanana kadar hiçbir başvuru elle onaylanamaz (güvenli kapalı).
create table private.recovery_operators (
  user_id uuid primary key references auth.users (id) on delete cascade,
  created_at timestamptz not null default now()
);

-- Tam kurtarma günlüğü. Ailenin gördüğü `audit_events` başvuranı açıklamaz.
create table private.recovery_log (
  id bigint generated always as identity primary key,
  request_id uuid not null,
  device_id uuid not null,
  event text not null check (event ~ '^[a-z_]{3,48}$'),
  actor_type text not null check (actor_type in ('claimant', 'owner', 'device', 'operator')),
  actor_id uuid,
  reference text check (char_length(reference) <= 64),
  at timestamptz not null default now()
);

alter table private.device_recovery_keys enable row level security;
alter table private.recovery_requests enable row level security;
alter table private.recovery_operators enable row level security;
alter table private.recovery_log enable row level security;

-- Sahipliği doğrulanmamış ya da iptal edilmiş cihaza politika ATANAMAZ.
create function private.require_confirmed_ownership() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  if not exists (select 1 from public.devices d
                  where d.id = new.device_id and d.status = 'active'
                    and d.ownership_confirmed_at is not null) then
    raise exception 'ownership_not_confirmed' using errcode = '23514';
  end if;
  return new;
end $$;
create trigger require_confirmed_ownership before insert on public.device_policy_assignments
  for each row execute function private.require_confirmed_ownership();

-- ── Yardımcılar ─────────────────────────────────────────────────────────────

create function private.new_secret(p_length integer) returns text
language sql volatile set search_path = '' as $$
  select string_agg(substr('23456789ABCDEFGHJKLMNPQRSTUVWXYZ', (get_byte(b, i) & 31) + 1, 1), '')
    from (select extensions.gen_random_bytes(p_length) as b) r, generate_series(0, p_length - 1) as i;
$$;

create function private.clean_secret(p text) returns text
language sql immutable set search_path = '' as $$
  select upper(regexp_replace(coalesce(left(p, 64), ''), '[[:space:]-]', '', 'g'));
$$;

-- Amaç özetin içindedir: bir türdeki sır başka yerde kullanılamaz.
create function private.secret_hash(p_purpose text, p_secret text) returns text
language sql immutable set search_path = '' as $$
  select encode(extensions.digest('kindora-' || p_purpose || '-v1:' || p_secret, 'sha256'), 'hex');
$$;

-- Cihaz ekranında "hangi hesaba bağlanıyor?" sorusunun yanıtı: a***t@example.test
create function private.owner_hint(p_user uuid) returns text
language sql stable security definer set search_path = '' as $$
  select left(left(e, 1) || '***' || case when strpos(e, '@') > 3 then substr(e, strpos(e, '@') - 1, 1) else '' end
         || substr(e, strpos(e, '@')), 60)
    from (select u.email::text as e from auth.users u where u.id = p_user) x;
$$;

create function private.log_recovery(p_req private.recovery_requests, p_event text, p_type text,
  p_actor uuid, p_reference text default null)
returns void language sql security definer set search_path = '' as $$
  insert into private.recovery_log (request_id, device_id, event, actor_type, actor_id, reference)
  values (p_req.id, p_req.device_id, p_event, p_type, p_actor, p_reference);
$$;

create function private.expire_recoveries() returns void
language sql security definer set search_path = '' as $$
  update private.recovery_requests
     set status = 'expired', code_hash = null, decided_at = now()
   where status in ('pending', 'claimed', 'reviewing') and expires_at <= now();
$$;

-- Cihazın bağını kapatır; anahtar o anda geçersizleşir. Aile verisi yerinde
-- kalır, kimseye taşınmaz.
create function private.release_device(p_device uuid, p_by uuid) returns void
language plpgsql security definer set search_path = '' as $$
begin
  update public.devices set status = 'revoked', revoked_at = now(), revoked_by = p_by
   where id = p_device and status = 'active';
  update public.device_credentials set revoked_at = now()
   where device_id = p_device and revoked_at is null;
  delete from private.device_recovery_keys where device_id = p_device;
  update private.recovery_requests set status = 'released', code_hash = null, decided_at = now()
   where device_id = p_device and status in ('pending', 'claimed', 'reviewing');
end $$;

create function private.set_recovery_key(p_device uuid) returns text
language plpgsql security definer set search_path = '' as $$
declare
  v_key text := private.new_secret(20);
begin
  insert into private.device_recovery_keys (device_id, key_hash)
  values (p_device, private.secret_hash('recovery-key', v_key))
  on conflict (device_id) do update set key_hash = excluded.key_hash, created_at = now();
  return v_key;
end $$;

-- ── Ebeveyn: ilk sahiplenme ─────────────────────────────────────────────────

create or replace function public.claim_pairing_code(p_family_id uuid, p_code text) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_key text := private.new_secret(16);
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
  -- Süre bir kez yenilenir: cihazdaki onay için zaman gerekir.
  update public.device_pairing_requests
     set status = 'claimed', code_hash = null, family_id = p_family_id, claimed_by = v_user,
         approval_hash = private.secret_hash('approval', v_key),
         expires_at = now() + interval '15 minutes'
   where code_hash = private.code_hash(private.clean_secret(p_code))
     and status = 'pending' and expires_at > now()
   returning * into v_req;
  if not found then return private.deny('invalid_code'); end if;
  perform private.audit(p_family_id, 'parent', v_user, 'pairing_claimed', v_req.id);
  return jsonb_build_object('ok', true, 'request_id', v_req.id, 'device_name', v_req.device_name,
    'platform', v_req.platform, 'check_number', v_req.check_number, 'expires_at', v_req.expires_at,
    -- Yalnız bu yanıtta görünür; sunucuda özeti kalır.
    'approval_key', v_key);
end $$;

create or replace function public.approve_pairing(p_request_id uuid, p_child_id uuid, p_device_name text)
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
  -- Başka ailenin isteği ile var olmayan istek ayırt edilmez. Onayı, onay
  -- anahtarının verildiği hesap tamamlar.
  if not found or v_req.family_id is null or not private.is_family_parent(v_req.family_id)
     or v_req.claimed_by is distinct from v_user then
    return private.deny('not_authorized');
  end if;
  if v_req.status <> 'claimed' or v_req.expires_at <= now() then
    return private.deny('pairing_closed');
  end if;
  if not exists (select 1 from public.children
                  where id = p_child_id and family_id = v_req.family_id) then
    return private.deny('child_not_found');
  end if;
  if v_req.locally_approved_at is null then return private.deny('local_approval_required'); end if;
  insert into public.devices (family_id, child_id, name, platform, agent_version, paired_by,
    ownership_confirmed_at, account_kind)
  values (v_req.family_id, p_child_id, p_device_name, v_req.platform, v_req.agent_version, v_user,
    now(), v_req.account_kind)
  returning id into v_device;
  insert into public.device_credentials (device_id, public_key, key_thumbprint)
  values (v_device, v_req.public_key, v_req.key_thumbprint);
  update public.device_pairing_requests
     set status = 'approved', device_id = v_device, decided_at = now() where id = v_req.id;
  perform private.audit(v_req.family_id, 'parent', v_user, 'device_paired', v_device);
  return jsonb_build_object('ok', true, 'device_id', v_device,
    'recovery_key', private.set_recovery_key(v_device));
end $$;

create or replace function public.revoke_device(p_device_id uuid) returns jsonb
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
  insert into private.recovery_log (request_id, device_id, event, actor_type, actor_id)
  select id, device_id, 'released_by_owner', 'owner', v_user from private.recovery_requests
   where device_id = v_dev.id and status in ('claimed', 'reviewing');
  perform private.release_device(v_dev.id, v_user);
  perform private.audit(v_dev.family_id, 'parent', v_user, 'device_revoked', v_dev.id);
  return jsonb_build_object('ok', true);
end $$;

-- Kurtarma anahtarını yeniler; eskisi o anda geçersizleşir.
create function public.rotate_recovery_key(p_device_id uuid) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_dev public.devices;
begin
  select * into v_dev from public.devices where id = p_device_id for update;
  if v_user is null or not found or not private.is_family_parent(v_dev.family_id)
     or v_dev.status <> 'active' then
    return private.deny('not_authorized');
  end if;
  perform private.audit(v_dev.family_id, 'parent', v_user, 'recovery_key_rotated', v_dev.id);
  return jsonb_build_object('ok', true, 'recovery_key', private.set_recovery_key(v_dev.id));
end $$;

-- ── Ebeveyn: kurtarma ───────────────────────────────────────────────────────

-- Kod yalnız başvuru açar. Yanıt, cihazın bağlı olduğu aile hakkında bilgi vermez.
create function public.claim_recovery_code(p_code text) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_key text := private.new_secret(16);
  v_req private.recovery_requests;
begin
  if v_user is null then return private.deny('not_verified_parent'); end if;
  if not private.take_rate('claim', v_user::text, 10, interval '15 minutes') then
    return private.deny('rate_limited');
  end if;
  perform private.expire_recoveries();
  update private.recovery_requests
     set status = 'claimed', code_hash = null, requested_by = v_user,
         approval_hash = private.secret_hash('recovery-approval', v_key),
         expires_at = now() + interval '15 minutes'
   where code_hash = private.secret_hash('recovery-code', private.clean_secret(p_code))
     and status = 'pending'
   returning * into v_req;
  if not found then return private.deny('invalid_code'); end if;
  perform private.log_recovery(v_req, 'claimed', 'claimant', v_user);
  return jsonb_build_object('ok', true, 'request_id', v_req.id,
    'check_number', v_req.check_number, 'approval_key', v_key);
end $$;

-- Önceki sahibe verilmiş kurtarma anahtarı: tanımlı güvenilir kanıt.
create function public.recover_with_key(p_request_id uuid, p_recovery_key text) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_req private.recovery_requests;
  v_family uuid;
begin
  perform private.expire_recoveries();
  select * into v_req from private.recovery_requests where id = p_request_id for update;
  if v_user is null or not found or v_req.requested_by is distinct from v_user then
    return private.deny('not_authorized');
  end if;
  if v_req.status <> 'reviewing' then return private.deny('recovery_closed'); end if;
  if v_req.key_failures >= 5 then return private.deny('rate_limited'); end if;
  if not exists (select 1 from private.device_recovery_keys k where k.device_id = v_req.device_id
      and k.key_hash = private.secret_hash('recovery-key', private.clean_secret(p_recovery_key))) then
    update private.recovery_requests set key_failures = key_failures + 1 where id = v_req.id;
    perform private.log_recovery(v_req, 'recovery_key_wrong', 'claimant', v_user);
    return private.deny('wrong_recovery_key');
  end if;
  select family_id into v_family from public.devices where id = v_req.device_id for update;
  perform private.release_device(v_req.device_id, null);
  perform private.log_recovery(v_req, 'released_by_key', 'claimant', v_user);
  perform private.audit(v_family, 'recovery', null, 'device_released_by_recovery', v_req.device_id);
  return jsonb_build_object('ok', true);
end $$;

create function public.withdraw_recovery(p_request_id uuid) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_req private.recovery_requests;
begin
  select * into v_req from private.recovery_requests where id = p_request_id for update;
  if v_user is null or not found or v_req.requested_by is distinct from v_user then
    return private.deny('not_authorized');
  end if;
  if v_req.status not in ('claimed', 'reviewing') then return private.deny('recovery_closed'); end if;
  update private.recovery_requests set status = 'cancelled', decided_at = now() where id = v_req.id;
  perform private.log_recovery(v_req, 'withdrawn', 'claimant', v_user);
  return jsonb_build_object('ok', true);
end $$;

-- Mevcut sahibin itirazı kaydedilir; başvuruyu kendiliğinden kapatmaz (yanlış
-- sahip, meşru ebeveyni süresiz engelleyememeli). Kararı yetkili kişi verir.
create function public.object_recovery(p_request_id uuid) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  v_user uuid := private.current_parent();
  v_req private.recovery_requests;
  v_family uuid;
begin
  select * into v_req from private.recovery_requests where id = p_request_id for update;
  if found then select family_id into v_family from public.devices where id = v_req.device_id; end if;
  if v_user is null or v_family is null or v_req.status <> 'reviewing'
     or not private.is_family_parent(v_family) then
    return private.deny('not_authorized');
  end if;
  if v_req.objected_at is null then
    update private.recovery_requests set objected_at = now() where id = v_req.id;
    perform private.log_recovery(v_req, 'objected', 'owner', v_user);
    perform private.audit(v_family, 'parent', v_user, 'recovery_objected', v_req.device_id);
  end if;
  return jsonb_build_object('ok', true);
end $$;

-- `mine`: başvuranın kendi başvuruları (karşı aile hakkında bilgi yok).
-- `notices`: ailemin cihazları için açılmış başvurular (başvuran açıklanmaz).
create function public.recovery_overview() returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'mine', coalesce((select jsonb_agg(jsonb_build_object('id', r.id, 'status', r.status,
        'check_number', r.check_number, 'created_at', r.created_at, 'decidable_at', r.decidable_at)
        order by r.created_at desc)
      from private.recovery_requests r
     where r.requested_by = private.current_parent()
       and (r.expires_at > now() or r.status not in ('claimed', 'reviewing'))
       and r.created_at > now() - interval '60 days'), '[]'::jsonb),
    'notices', coalesce((select jsonb_agg(jsonb_build_object('id', r.id, 'device_id', r.device_id,
        'created_at', r.created_at, 'objected', r.objected_at is not null) order by r.created_at)
      from private.recovery_requests r join public.devices d on d.id = r.device_id
     where r.status = 'reviewing' and r.expires_at > now()
       and private.is_family_parent(d.family_id)), '[]'::jsonb));
$$;

-- Yetkili kişinin kararı (yalnız sunucu tarafı; istemciden çağrılamaz). Onay
-- cihazı başvurana VERMEZ, yalnız eski bağı kapatır.
create function public.recovery_decide(p_request_id uuid, p_operator uuid, p_release boolean, p_reference text)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  v_req private.recovery_requests;
  v_family uuid;
begin
  if not exists (select 1 from private.recovery_operators where user_id = p_operator) then
    return private.deny('not_authorized');
  end if;
  if p_reference is null or p_reference !~ '^[A-Za-z0-9-]{3,64}$' then
    return private.deny('reference_required');
  end if;
  perform private.expire_recoveries();
  select * into v_req from private.recovery_requests where id = p_request_id for update;
  if not found or v_req.status <> 'reviewing' then return private.deny('recovery_closed'); end if;
  select family_id into v_family from public.devices where id = v_req.device_id for update;
  -- Kimse kendi başvurusu ya da kendi ailesi hakkında karar veremez.
  if v_req.requested_by is not distinct from p_operator or exists (
      select 1 from public.family_members where family_id = v_family and user_id = p_operator) then
    return private.deny('not_authorized');
  end if;
  if not p_release then
    update private.recovery_requests set status = 'denied', decided_at = now() where id = v_req.id;
    perform private.log_recovery(v_req, 'denied', 'operator', p_operator, p_reference);
    perform private.audit(v_family, 'recovery', null, 'recovery_denied', v_req.device_id);
    return jsonb_build_object('ok', true);
  end if;
  -- Mevcut sahibin görüp itiraz edebilmesi için bekleme süresi.
  if now() < v_req.decidable_at then return private.deny('too_early'); end if;
  perform private.release_device(v_req.device_id, null);
  perform private.log_recovery(v_req, 'released_by_operator', 'operator', p_operator, p_reference);
  perform private.audit(v_family, 'recovery', null, 'device_released_by_recovery', v_req.device_id);
  return jsonb_build_object('ok', true);
end $$;

-- ── Cihaz işlevleri (yalnız service_role; çağıran imzayı DOĞRULAMIŞTIR) ─────

create or replace function public.device_api_pairing_status(p_thumbprint text, p_nonce text, p_pairing_id uuid)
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
  if v_req.status in ('claimed', 'approved') then
    v_out := v_out || jsonb_build_object('owner_hint', private.owner_hint(v_req.claimed_by),
      'locally_approved', v_req.locally_approved_at is not null);
  end if;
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

-- Cihazda yönetici izniyle girilen onay anahtarı.
create function public.device_api_local_approval(p_thumbprint text, p_nonce text, p_subject text,
  p_approval_key text, p_account_kind text)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  v_pair public.device_pairing_requests;
  v_rec private.recovery_requests;
  v_family uuid;
  v_key text := private.clean_secret(p_approval_key);
begin
  if not private.use_nonce(p_thumbprint, p_nonce) then return private.deny('replayed'); end if;
  if p_subject = 'pairing' then
    perform private.expire_pairings();
    select * into v_pair from public.device_pairing_requests
     where key_thumbprint = p_thumbprint for update;
    if not found or v_pair.status <> 'claimed' then return private.deny('pairing_closed'); end if;
    -- Günlük hesap yönetici ise cihazdaki onay ebeveynden gelmiş sayılamaz.
    if p_account_kind is distinct from 'standard'
       and not (p_account_kind is not distinct from 'dev' and v_pair.platform = 'dev') then
      return private.deny('account_not_supported');
    end if;
    if v_pair.approval_hash is distinct from private.secret_hash('approval', v_key) then
      update public.device_pairing_requests set approval_failures = approval_failures + 1,
             status = case when approval_failures >= 4 then 'rejected' else status end,
             decided_at = case when approval_failures >= 4 then now() end
       where id = v_pair.id;
      perform private.audit(v_pair.family_id, 'device', null, 'local_approval_wrong', v_pair.id);
      return private.deny('wrong_approval');
    end if;
    -- Aynı isteğin yinelenmesi (yanıt kaybolduysa) yeni bir etki doğurmaz.
    if v_pair.locally_approved_at is null then
      update public.device_pairing_requests
         set locally_approved_at = now(), account_kind = p_account_kind where id = v_pair.id;
      perform private.audit(v_pair.family_id, 'device', null, 'local_approval_given', v_pair.id);
    end if;
    return jsonb_build_object('ok', true);
  end if;

  perform private.expire_recoveries();
  select * into v_rec from private.recovery_requests
   where key_thumbprint = p_thumbprint and status in ('claimed', 'reviewing') for update;
  if not found then return private.deny('recovery_closed'); end if;
  if v_rec.approval_hash is distinct from private.secret_hash('recovery-approval', v_key) then
    if v_rec.status = 'claimed' then
      update private.recovery_requests set approval_failures = approval_failures + 1,
             status = case when approval_failures >= 4 then 'denied' else status end,
             decided_at = case when approval_failures >= 4 then now() end
       where id = v_rec.id;
    end if;
    perform private.log_recovery(v_rec, 'local_approval_wrong', 'device', null);
    return private.deny('wrong_approval');
  end if;
  if v_rec.status = 'claimed' then
    -- Hesap türü burada karar vermez, yalnız incelemeye kanıt olarak yazılır.
    update private.recovery_requests
       set status = 'reviewing', account_kind = left(p_account_kind, 16),
           decidable_at = now() + interval '72 hours', expires_at = now() + interval '30 days'
     where id = v_rec.id;
    select family_id into v_family from public.devices where id = v_rec.device_id;
    perform private.log_recovery(v_rec, 'local_approval_given', 'device', null, p_account_kind);
    perform private.audit(v_family, 'recovery', null, 'recovery_requested', v_rec.device_id);
  end if;
  return jsonb_build_object('ok', true);
end $$;

create function public.device_api_recovery_start(p_thumbprint text, p_nonce text, p_check_number text)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  v_code text := private.new_secret(8);
  v_device uuid;
  v_req private.recovery_requests;
begin
  if not private.use_nonce(p_thumbprint, p_nonce) then return private.deny('replayed'); end if;
  select d.id into v_device from public.device_credentials c
    join public.devices d on d.id = c.device_id
   where c.key_thumbprint = p_thumbprint and c.revoked_at is null and d.status = 'active'
   for update of d;
  if not found then return private.deny('device_revoked'); end if;
  if not private.take_rate('recovery_start', v_device::text, 10, interval '1 hour') then
    return private.deny('rate_limited');
  end if;
  perform private.expire_recoveries();
  if exists (select 1 from private.recovery_requests
              where device_id = v_device and status = 'reviewing') then
    return private.deny('recovery_open');
  end if;
  update private.recovery_requests set status = 'cancelled', code_hash = null, decided_at = now()
   where device_id = v_device and status in ('pending', 'claimed');
  insert into private.recovery_requests (device_id, key_thumbprint, check_number, code_hash, expires_at)
  values (v_device, p_thumbprint, p_check_number, private.secret_hash('recovery-code', v_code),
    now() + interval '10 minutes')
  returning * into v_req;
  return jsonb_build_object('ok', true, 'recovery_id', v_req.id, 'code', v_code, 'expires_in_secs', 600);
end $$;

create function public.device_api_recovery_status(p_thumbprint text, p_nonce text, p_recovery_id uuid)
returns jsonb language plpgsql security definer set search_path = '' as $$
declare
  v_req private.recovery_requests;
begin
  if not private.use_nonce(p_thumbprint, p_nonce) then return private.deny('replayed'); end if;
  perform private.expire_recoveries();
  select * into v_req from private.recovery_requests
   where id = p_recovery_id and key_thumbprint = p_thumbprint;
  if not found then return private.deny('unknown_recovery'); end if;
  return jsonb_build_object('ok', true, 'status', v_req.status,
    'expires_in_secs', least(3600, greatest(0, extract(epoch from v_req.expires_at - now())))::int)
    || case when v_req.status = 'claimed'
         then jsonb_build_object('owner_hint', private.owner_hint(v_req.requested_by)) else '{}'::jsonb end;
end $$;

-- ── Yetkiler ────────────────────────────────────────────────────────────────

-- Varsayılan yetkilere güvenilmez: hepsi kapatılır, sonra tek tek açılır.
revoke execute on all functions in schema public from public, anon, authenticated;
revoke execute on all functions in schema private from public, anon, authenticated;
grant execute on function private.current_parent(), private.is_family_parent(uuid),
  private.is_display_name(text) to authenticated;
grant execute on function public.create_family(text), public.claim_pairing_code(uuid, text),
  public.approve_pairing(uuid, uuid, text), public.reject_pairing(uuid),
  public.revoke_device(uuid) to authenticated;

grant execute on function public.rotate_recovery_key(uuid), public.claim_recovery_code(text),
  public.recover_with_key(uuid, text), public.withdraw_recovery(uuid),
  public.object_recovery(uuid), public.recovery_overview() to authenticated;

grant execute on function public.recovery_decide(uuid, uuid, boolean, text),
  public.device_api_local_approval(text, text, text, text, text),
  public.device_api_recovery_start(text, text, text),
  public.device_api_recovery_status(text, text, uuid) to service_role;
