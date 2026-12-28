-- P2.B: aileler arası yalıtım ve istemci yetkileri. Bütün veri sentetiktir;
-- işlem sonunda geri alınır.
begin;
create extension if not exists pgtap with schema extensions;
create schema tap;
grant usage on schema tap to authenticated;
set local search_path = public, extensions, tap;
select no_plan();

-- Yardımcı: sonraki sorgular bu kullanıcının API isteği gibi çalışır.
create function tap.act_as(p_user uuid) returns void language plpgsql as $$
begin
  perform set_config('request.jwt.claims',
    json_build_object('sub', p_user, 'role', 'authenticated')::text, true);
  perform set_config('role', 'authenticated', true);
end $$;

insert into auth.users (id, email, email_confirmed_at, raw_user_meta_data) values
  ('a0000000-0000-0000-0000-000000000001', 'a@example.test', now(), '{"display_name":"Ebeveyn A"}'),
  ('b0000000-0000-0000-0000-000000000001', 'b@example.test', now(), '{}'),
  ('c0000000-0000-0000-0000-000000000001', 'c@example.test', null, '{"display_name":"Doğrulanmamış"}'),
  ('d0000000-0000-0000-0000-000000000001', 'd@example.test', now(), '{}');
insert into families (id, name) values
  ('aa000000-0000-0000-0000-000000000001', 'Aile A'),
  ('bb000000-0000-0000-0000-000000000001', 'Aile B');
insert into family_members (family_id, user_id, role, status) values
  ('aa000000-0000-0000-0000-000000000001', 'a0000000-0000-0000-0000-000000000001', 'owner', 'active'),
  ('aa000000-0000-0000-0000-000000000001', 'c0000000-0000-0000-0000-000000000001', 'parent', 'active'),
  ('aa000000-0000-0000-0000-000000000001', 'd0000000-0000-0000-0000-000000000001', 'parent', 'removed'),
  ('bb000000-0000-0000-0000-000000000001', 'b0000000-0000-0000-0000-000000000001', 'owner', 'active');
insert into children (id, family_id, display_name) values
  ('ac000000-0000-0000-0000-000000000001', 'aa000000-0000-0000-0000-000000000001', 'Çocuk A'),
  ('bc000000-0000-0000-0000-000000000001', 'bb000000-0000-0000-0000-000000000001', 'Çocuk B');
insert into devices (id, family_id, child_id, name, platform) values
  ('ad000000-0000-0000-0000-000000000001', 'aa000000-0000-0000-0000-000000000001', 'ac000000-0000-0000-0000-000000000001', 'PC A', 'windows'),
  ('bd000000-0000-0000-0000-000000000001', 'bb000000-0000-0000-0000-000000000001', 'bc000000-0000-0000-0000-000000000001', 'PC B', 'windows');
insert into device_credentials (device_id, public_key, key_thumbprint) values
  ('ad000000-0000-0000-0000-000000000001', repeat('A', 87), repeat('A', 43)),
  ('bd000000-0000-0000-0000-000000000001', repeat('B', 87), repeat('B', 43));
insert into device_pairing_requests (id, status, public_key, key_thumbprint, check_number, device_name, platform, family_id, expires_at) values
  ('ae000000-0000-0000-0000-000000000001', 'claimed', repeat('C', 87), repeat('C', 43), '123456', 'Yeni A', 'windows', 'aa000000-0000-0000-0000-000000000001', now() + interval '5 min'),
  ('be000000-0000-0000-0000-000000000001', 'claimed', repeat('D', 87), repeat('D', 43), '123456', 'Yeni B', 'windows', 'bb000000-0000-0000-0000-000000000001', now() + interval '5 min');
update device_pairing_requests set claimed_by = case device_name
  when 'Yeni A' then 'a0000000-0000-0000-0000-000000000001'::uuid
  else 'b0000000-0000-0000-0000-000000000001' end;
select throws_ok($$insert into device_policy_assignments (device_id, family_id, version, rules) values ('ad000000-0000-0000-0000-000000000001','aa000000-0000-0000-0000-000000000001',1,'{}')$$,
  '23514', 'ownership_not_confirmed', 'sahipliği doğrulanmamış cihaza politika atanamaz');
update devices set ownership_confirmed_at = now();
insert into device_policy_assignments (device_id, family_id, version, rules) values
  ('ad000000-0000-0000-0000-000000000001', 'aa000000-0000-0000-0000-000000000001', 1, '{}'),
  ('bd000000-0000-0000-0000-000000000001', 'bb000000-0000-0000-0000-000000000001', 1, '{}');
insert into audit_events (family_id, actor_type, action) values
  ('aa000000-0000-0000-0000-000000000001', 'parent', 'family_created'),
  ('bb000000-0000-0000-0000-000000000001', 'parent', 'family_created');

-- ── Şema: her tabloda RLS ──
select is((select count(*)::int from pg_class c join pg_namespace n on n.oid = c.relnamespace
            where n.nspname in ('public', 'private') and c.relkind = 'r' and not c.relrowsecurity),
  0, 'public ve private şemalarındaki her tabloda RLS açık');
select is((select count(*)::int from pg_class c join pg_namespace n on n.oid = c.relnamespace
            where n.nspname = 'public' and c.relkind = 'r'
              and has_table_privilege('anon', c.oid, 'select, insert, update, delete, truncate')),
  0, 'anon hiçbir tabloya erişemez');
select is((select count(*)::int from pg_proc p join pg_namespace n on n.oid = p.pronamespace
            where n.nspname in ('public', 'private') and has_function_privilege('anon', p.oid, 'execute')),
  0, 'anon hiçbir işlevi çağıramaz');
select is((select count(*)::int from pg_proc p join pg_namespace n on n.oid = p.pronamespace
            where n.nspname in ('public', 'private') and p.prosecdef
              and not coalesce(p.proconfig @> array['search_path=""'], false)),
  0, 'her SECURITY DEFINER işlevinde search_path sabit');
select is((select count(*)::int from pg_proc p join pg_namespace n on n.oid = p.pronamespace
            where n.nspname = 'public' and p.proname like 'device\_api\_%'
              and has_function_privilege('authenticated', p.oid, 'execute')),
  0, 'ebeveyn oturumu cihaz işlevlerini çağıramaz');
select is((select display_name from profiles where id = 'b0000000-0000-0000-0000-000000000001'),
  'Ebeveyn', 'ad verilmemişse profil varsayılan adla açılır');

-- ── Ebeveyn A ──
select tap.act_as('a0000000-0000-0000-0000-000000000001');
select results_eq('select name from families', array['Aile A'], 'A yalnız kendi ailesini görür');
select results_eq('select display_name from children', array['Çocuk A'], 'A yalnız kendi çocuğunu görür');
select results_eq('select name from devices', array['PC A'], 'A yalnız kendi cihazını görür');
select results_eq('select device_name from device_pairing_requests', array['Yeni A'], 'A yalnız kendi eşleştirme isteğini görür');
select is((select count(*)::int from device_policy_assignments), 1, 'A yalnız kendi politika atamasını görür');
select is((select count(*)::int from audit_events), 1, 'A yalnız kendi denetim kaydını görür');
select is((select count(*)::int from family_members where family_id <> 'aa000000-0000-0000-0000-000000000001'), 0, 'A başka ailenin üyelerini görmez');
select is((select count(*)::int from profiles), 1, 'A yalnız kendi profilini görür');

select throws_ok('select * from device_credentials', '42501', null, 'cihaz anahtar kayıtları ebeveyne kapalı');
select throws_ok('select code_hash from device_pairing_requests', '42501', null, 'kod özeti ebeveyne kapalı');
select throws_ok('select approval_hash from device_pairing_requests', '42501', null, 'onay anahtarı özeti ebeveyne kapalı');
select throws_ok('select public_key from device_pairing_requests', '42501', null, 'anahtar ebeveyne kapalı');
select throws_ok('select * from private.rate_events', '42501', null, 'private tablolar kapalı');

select throws_ok($$insert into children (family_id, display_name) values ('bb000000-0000-0000-0000-000000000001', 'Sızma')$$,
  '42501', null, 'A, B ailesine çocuk ekleyemez');
select lives_ok($$update children set display_name = 'Sızma' where id = 'bc000000-0000-0000-0000-000000000001'$$,
  'B çocuğunu güncelleme denemesi hiçbir satıra değmez');
select throws_ok($$update children set family_id = 'bb000000-0000-0000-0000-000000000001'$$, '42501', null, 'çocuk başka aileye taşınamaz');
select throws_ok('delete from children', '42501', null, 'çocuk doğrudan silinemez');
select throws_ok($$update devices set status = 'active'$$, '42501', null, 'cihaz doğrudan güncellenemez');
select throws_ok($$insert into devices (family_id, child_id, name, platform) values ('aa000000-0000-0000-0000-000000000001','ac000000-0000-0000-0000-000000000001','x','windows')$$,
  '42501', null, 'cihaz eşleştirme dışında eklenemez');
select throws_ok($$insert into family_members (family_id, user_id, role) values ('bb000000-0000-0000-0000-000000000001','a0000000-0000-0000-0000-000000000001','owner')$$,
  '42501', null, 'A kendini B ailesine ekleyemez');
select throws_ok($$insert into device_policy_assignments (device_id, family_id, version, rules) values ('ad000000-0000-0000-0000-000000000001','aa000000-0000-0000-0000-000000000001',2,'{}')$$,
  '42501', null, 'politika ataması istemciden yazılamaz');
select throws_ok('delete from audit_events', '42501', null, 'denetim kaydı silinemez');
select throws_ok('truncate families cascade', '42501', null, 'tablo boşaltılamaz');

select is(claim_pairing_code('bb000000-0000-0000-0000-000000000001', 'ABCD2345') ->> 'error', 'not_authorized', 'A, B ailesi adına kod kullanamaz');
select is(approve_pairing('be000000-0000-0000-0000-000000000001', 'ac000000-0000-0000-0000-000000000001', 'x') ->> 'error', 'not_authorized', 'A, B isteğini onaylayamaz');
select is(reject_pairing('be000000-0000-0000-0000-000000000001') ->> 'error', 'not_authorized', 'A, B isteğini reddedemez');
select is(revoke_device('bd000000-0000-0000-0000-000000000001') ->> 'error', 'not_authorized', 'A, B cihazını kaldıramaz');
select is(approve_pairing('ae000000-0000-0000-0000-000000000001', 'bc000000-0000-0000-0000-000000000001', 'x') ->> 'error', 'child_not_found', 'cihaz başka ailenin çocuğuna bağlanamaz');
reset role;
select is((select display_name from children where id = 'bc000000-0000-0000-0000-000000000001'), 'Çocuk B', 'B verisi değişmedi');
select is((select status from devices where id = 'bd000000-0000-0000-0000-000000000001'), 'active', 'B cihazı değişmedi');

-- ── Oturum açmış olmak yetki değildir ──
select tap.act_as('c0000000-0000-0000-0000-000000000001');
select is((select count(*)::int from families), 0, 'e-postası doğrulanmamış üye aileyi göremez');
select is(create_family('Yeni') ->> 'error', 'not_verified_parent', 'doğrulanmamış hesap aile kuramaz');
select is(revoke_device('ad000000-0000-0000-0000-000000000001') ->> 'error', 'not_authorized', 'doğrulanmamış hesap cihaz kaldıramaz');
reset role;
select tap.act_as('d0000000-0000-0000-0000-000000000001');
select is((select count(*)::int from devices), 0, 'aileden çıkarılan üye cihazları göremez');
select is(approve_pairing('ae000000-0000-0000-0000-000000000001', 'ac000000-0000-0000-0000-000000000001', 'x') ->> 'error', 'not_authorized', 'aileden çıkarılan üye onaylayamaz');
reset role;

-- ── Yapısal kısıtlar (sunucu işlevi hatalı olsa bile) ──
select throws_ok($$insert into devices (family_id, child_id, name, platform) values ('aa000000-0000-0000-0000-000000000001','bc000000-0000-0000-0000-000000000001','x','windows')$$,
  '23503', null, 'cihaz ile çocuk farklı ailede olamaz');
select throws_ok($$insert into device_policy_assignments (device_id, family_id, version, rules, superseded_at) values ('ad000000-0000-0000-0000-000000000001','bb000000-0000-0000-0000-000000000001',2,'{}', now())$$,
  '23503', null, 'politika ataması cihazın ailesiyle uyuşmalı');
select throws_ok($$insert into device_credentials (device_id, public_key, key_thumbprint) values ('ad000000-0000-0000-0000-000000000001', repeat('E',87), repeat('E',43))$$,
  '23505', null, 'cihazın tek etkin anahtarı olur');

select * from finish();
rollback;
