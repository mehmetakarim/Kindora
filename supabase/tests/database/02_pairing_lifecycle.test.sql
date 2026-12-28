-- P2.B: eşleştirme durum makinesi, tek kullanım, süre, hız sınırı, iptal.
begin;
create extension if not exists pgtap with schema extensions;
create schema tap;
grant usage on schema tap to authenticated;
set local search_path = public, extensions, tap;
select no_plan();

create function tap.act_as(p_user uuid) returns void language plpgsql as $$
begin
  perform set_config('request.jwt.claims',
    json_build_object('sub', p_user, 'role', 'authenticated')::text, true);
  perform set_config('role', 'authenticated', true);
end $$;
-- Cihaz uçlarını service_role gibi çağırır. n: anahtarı ve istek numarasını türetir.
create function tap.start(k text, n text, ip text default 'ip1') returns jsonb language sql as $$
  select public.device_api_pairing_start(repeat(k, 43), n, repeat(k, 87), '000123', 'PC', 'windows', '0.1.0', ip) $$;
create function tap.approve_here(k text, n text, p_key text, kind text default 'standard') returns jsonb language sql as $$
  select public.device_api_local_approval(repeat(k, 43), n, 'pairing', p_key, kind) $$;

insert into auth.users (id, email, email_confirmed_at) values
  ('a0000000-0000-0000-0000-000000000001', 'a@example.test', now()),
  ('b0000000-0000-0000-0000-000000000001', 'b@example.test', now());
create table tap.r (k text primary key, v jsonb);
grant all on tap.r to authenticated;

select tap.act_as('a0000000-0000-0000-0000-000000000001');
insert into r values ('fam_a', create_family('Aile A'));
insert into children (family_id, display_name) select (v->>'family_id')::uuid, 'Çocuk A' from r where k = 'fam_a';
select is(create_family(' boşluklu ') ->> 'error', 'invalid_name', 'geçersiz aile adı reddedilir');
select is(create_family('2') ->> 'ok', 'true', 'ikinci aile');
select is(create_family('3') ->> 'ok', 'true', 'üçüncü aile');
select is(create_family('4') ->> 'error', 'family_limit', 'aile sayısı sınırlı');
reset role;
select tap.act_as('b0000000-0000-0000-0000-000000000001');
insert into r values ('fam_b', create_family('Aile B'));
insert into children (family_id, display_name) select (v->>'family_id')::uuid, 'Çocuk B' from r where k = 'fam_b';
reset role;

-- ── Başlatma ──
insert into r values ('s1', tap.start('A', 'n1'));
select matches((select v->>'code' from r where k='s1'), '^[2-9A-HJ-NP-Z]{8}$', 'kod 8 karakter, karışan harf yok');
select is((select (v->>'expires_in_secs')::int from r where k='s1'), 600, 'kod 10 dakika geçerli');
select is((select count(*)::int from device_pairing_requests where row_to_json(device_pairing_requests)::text like '%' || (select v->>'code' from r where k='s1') || '%'), 0, 'kodun kendisi saklanmaz');
select is(tap.start('A', 'n1') ->> 'error', 'replayed', 'aynı istek yeniden oynatılamaz');
select is(tap.start('A', 'n2') ->> 'error', 'key_reused', 'aynı anahtarla ikinci eşleştirme açılamaz');
select is(device_api_pairing_status(repeat('A',43), 'n3', (select (v->>'pairing_id')::uuid from r where k='s1')) ->> 'status', 'pending', 'cihaz beklediğini görür');
select is(device_api_pairing_status(repeat('Z',43), 'n4', (select (v->>'pairing_id')::uuid from r where k='s1')) ->> 'error', 'unknown_pairing', 'başka anahtar bu eşleştirmeyi göremez');
select is(device_api_sync(repeat('A',43), 'n5', '0.1.0') ->> 'error', 'unknown_device', 'onaysız cihaz eşitleyemez');

-- ── Kullanma: tek kullanım, aileler arası ──
select tap.act_as('a0000000-0000-0000-0000-000000000001');
insert into r select 'c1', claim_pairing_code((select (v->>'family_id')::uuid from r where k='fam_a'),
  lower(left(v->>'code', 4)) || '-' || right(v->>'code', 4)) from r where k = 's1';
select is((select v->>'ok' from r where k='c1'), 'true', 'kod küçük harf ve tireyle de kabul edilir');
select is((select v->>'check_number' from r where k='c1'), '000123', 'denetim sayısı döner');
select is(claim_pairing_code((select (v->>'family_id')::uuid from r where k='fam_a'), (select v->>'code' from r where k='s1')) ->> 'error', 'invalid_code', 'kod ikinci kez kullanılamaz');
reset role;
select is((select code_hash from device_pairing_requests where key_thumbprint = repeat('A',43)), null, 'kullanılan kodun özeti silinir');
select tap.act_as('b0000000-0000-0000-0000-000000000001');
select is(claim_pairing_code((select (v->>'family_id')::uuid from r where k='fam_b'), (select v->>'code' from r where k='s1')) ->> 'error', 'invalid_code', 'başka aile de kullanamaz');
select is(approve_pairing((select (v->>'request_id')::uuid from r where k='c1'), (select id from children), 'PC') ->> 'error', 'not_authorized', 'başka aile onaylayamaz');
reset role;
select is((select count(*)::int from devices), 0, 'kodun kullanılması cihaz oluşturmaz');
select is(device_api_sync(repeat('A',43), 'n6', '0.1.0') ->> 'error', 'unknown_device', 'onay beklerken cihaz yetkisizdir');

-- ── Onay: hesap + cihazda girilen anahtar birlikte ──
select matches((select v->>'approval_key' from r where k='c1'), '^[2-9A-HJ-NP-Z]{16}$', 'onay anahtarı yalnız kodu kullanan hesaba döner');
select is((select count(*)::int from device_pairing_requests q where row_to_json(q)::text like '%' || (select v->>'approval_key' from r where k='c1') || '%'), 0, 'onay anahtarının kendisi saklanmaz');
select tap.act_as('a0000000-0000-0000-0000-000000000001');
select is(approve_pairing((select (v->>'request_id')::uuid from r where k='c1'), (select id from children), 'PC') ->> 'error', 'local_approval_required', 'cihazda onay olmadan hesap tek başına sahiplenemez');
reset role;
select is((select count(*)::int from devices), 0, 'cihaz oluşmadı');
select is(tap.approve_here('A', 'p1', (select v->>'approval_key' from r where k='c1'), 'administrator') ->> 'error', 'account_not_supported', 'yönetici hesap türü doğru anahtarla da kabul edilmez');
select is(tap.approve_here('A', 'p2', (select v->>'approval_key' from r where k='c1'), 'unknown') ->> 'error', 'account_not_supported', 'bilinmeyen hesap türü reddedilir');
select is(tap.approve_here('A', 'p3', (select v->>'approval_key' from r where k='c1'), 'dev') ->> 'error', 'account_not_supported', 'Windows cihazı geliştirme türünü kullanamaz');
select is(tap.approve_here('A', 'p4', (select v->>'code' from r where k='s1')) ->> 'error', 'wrong_approval', 'eşleştirme kodu onay anahtarı yerine geçmez');
select is(tap.approve_here('Z', 'p5', (select v->>'approval_key' from r where k='c1')) ->> 'error', 'pairing_closed', 'anahtar başka cihazdan gönderilemez');
select is((select locally_approved_at from device_pairing_requests where key_thumbprint = repeat('A',43)), null, 'reddedilen denemeler onay sayılmaz');
select is(tap.approve_here('A', 'p6', lower((select v->>'approval_key' from r where k='c1'))) ->> 'ok', 'true', 'doğru anahtar cihazdan gelince onaylanır');
select is(tap.approve_here('A', 'p6', (select v->>'approval_key' from r where k='c1')) ->> 'error', 'replayed', 'aynı imzalı onay isteği yeniden oynatılamaz');
select is((select count(*)::int from devices), 0, 'cihazdaki onay tek başına sahiplik vermez');
select tap.act_as('a0000000-0000-0000-0000-000000000001');
insert into r select 'a1', approve_pairing((v->>'request_id')::uuid, (select id from children), 'Oda PC') from r where k='c1';
select is((select v->>'ok' from r where k='a1'), 'true', 'onaylandı');
select is(approve_pairing((select (v->>'request_id')::uuid from r where k='c1'), (select id from children), 'PC') ->> 'error', 'pairing_closed', 'ikinci onay cihaz üretmez');
select is(reject_pairing((select (v->>'request_id')::uuid from r where k='c1')) ->> 'error', 'pairing_closed', 'onaylanan istek reddedilemez');
reset role;
insert into r select 'st', device_api_pairing_status(repeat('A',43), 'n7', (v->>'pairing_id')::uuid) from r where k='s1';
select is((select v->>'device_id' from r where k='st'), (select v->>'device_id' from r where k='a1'), 'cihaz kimliğini öğrenir');
select is((select v->>'child_name' from r where k='st'), 'Çocuk A', 'çocuk adı döner');
select is((select v->>'owner_hint' from r where k='st'), 'a***@example.test', 'cihaz bağlandığı hesabı maskeli görür');
select is(tap.approve_here('A', 'p7', (select v->>'approval_key' from r where k='c1')) ->> 'error', 'pairing_closed', 'kullanılmış onay anahtarı yeniden geçmez');
select is((select ownership_confirmed_at is not null and account_kind = 'standard' from devices), true, 'sahiplik kanıtı cihaz kaydındadır');
select is(device_api_pairing_cancel(repeat('A',43), 'n8', (select (v->>'pairing_id')::uuid from r where k='s1')) ->> 'error', 'pairing_closed', 'onaydan sonra iptal edilemez');

-- ── Eşitleme ve politika sürümü ──
select is((device_api_sync(repeat('A',43), 'n9', '0.1.1') ->> 'policy_version')::int, 0, 'atanmış politika yok');
select is((select agent_version from devices), '0.1.1', 'agent sürümü yazılır');
select isnt((select last_seen_at from devices), null, 'görülme zamanı yazılır');
insert into device_policy_assignments (device_id, family_id, version, rules) select id, family_id, 3, '{}' from devices;
select is((device_api_sync(repeat('A',43), 'n10', '0.1.1') ->> 'policy_version')::int, 3, 'atanmış sürüm bildirilir');
select is(device_api_sync(repeat('A',43), 'n10', '0.1.1') ->> 'error', 'replayed', 'eşitleme yeniden oynatılamaz');

-- ── İptal ──
select tap.act_as('a0000000-0000-0000-0000-000000000001');
select is(revoke_device((select id from devices)) ->> 'ok', 'true', 'eşleştirme kaldırıldı');
select is(revoke_device((select id from devices)) ->> 'error', 'already_revoked', 'ikinci kaldırma etkisiz');
reset role;
select is(device_api_sync(repeat('A',43), 'n11', '0.1.1') ->> 'error', 'device_revoked', 'iptal edilen cihaz işlem yapamaz');
select is(tap.start('A', 'n12') ->> 'error', 'key_reused', 'iptal edilen anahtar yeniden eşleştirilemez');

-- ── Süre dolması ──
insert into r values ('s2', tap.start('B', 'm1'));
update device_pairing_requests set expires_at = now() - interval '1 second' where key_thumbprint = repeat('B',43);
select tap.act_as('a0000000-0000-0000-0000-000000000001');
select is(claim_pairing_code((select (v->>'family_id')::uuid from r where k='fam_a'), (select v->>'code' from r where k='s2')) ->> 'error', 'invalid_code', 'süresi dolmuş kod reddedilir');
reset role;
select is(device_api_pairing_status(repeat('B',43), 'm2', (select (v->>'pairing_id')::uuid from r where k='s2')) ->> 'status', 'expired', 'cihaz sürenin dolduğunu görür');

insert into r values ('s3', tap.start('C', 'k1'));
select tap.act_as('a0000000-0000-0000-0000-000000000001');
insert into r select 'c3', claim_pairing_code((select (v->>'family_id')::uuid from r where k='fam_a'), v->>'code') from r where k='s3';
reset role;
update device_pairing_requests set expires_at = now() - interval '1 second' where key_thumbprint = repeat('C',43);
select tap.act_as('a0000000-0000-0000-0000-000000000001');
select is(approve_pairing((select (v->>'request_id')::uuid from r where k='c3'), (select id from children), 'PC') ->> 'error', 'pairing_closed', 'süresi dolan istek onaylanamaz');
reset role;

-- ── Cihazdan iptal ve ret ──
insert into r values ('s4', tap.start('D', 'j1'));
select is(device_api_pairing_cancel(repeat('D',43), 'j2', (select (v->>'pairing_id')::uuid from r where k='s4')) ->> 'ok', 'true', 'cihaz isteğini iptal eder');
insert into r values ('s5', tap.start('E', 'j3'));
select tap.act_as('a0000000-0000-0000-0000-000000000001');
select is(claim_pairing_code((select (v->>'family_id')::uuid from r where k='fam_a'), (select v->>'code' from r where k='s4')) ->> 'error', 'invalid_code', 'iptal edilen kod kullanılamaz');
insert into r select 'c5', claim_pairing_code((select (v->>'family_id')::uuid from r where k='fam_a'), v->>'code') from r where k='s5';
select is(reject_pairing((select (v->>'request_id')::uuid from r where k='c5')) ->> 'ok', 'true', 'ebeveyn reddeder');
select is(approve_pairing((select (v->>'request_id')::uuid from r where k='c5'), (select id from children), 'PC') ->> 'error', 'pairing_closed', 'reddedilen istek onaylanamaz');

-- ── Kaba kuvvet: şimdiye dek 6 deneme; 10'dan sonrası doğru kodla bile kapalı ──
select claim_pairing_code((select (v->>'family_id')::uuid from r where k='fam_a'), 'ZZZZZZZZ') from generate_series(1, 4);
reset role;
insert into r values ('s6', tap.start('F', 'j4'));
select tap.act_as('a0000000-0000-0000-0000-000000000001');
select is(claim_pairing_code((select (v->>'family_id')::uuid from r where k='fam_a'), (select v->>'code' from r where k='s6')) ->> 'error', 'rate_limited', 'deneme sınırı doğru kodu da durdurur');
reset role;
select is((select status from device_pairing_requests where key_thumbprint = repeat('F',43)), 'pending', 'sınırlanan deneme isteği değiştirmez');

-- Aynı ağdan çok sayıda istek
select is((select count(*)::int from generate_series(1, 25) i,
  lateral (select device_api_pairing_start(lpad(i::text, 43, 'x'), 'q' || i, lpad(i::text, 87, 'x'), '000001', 'PC', 'windows', '1', 'ip2') as v) s
  where s.v ->> 'ok' = 'true'), 20, 'bir ağdan saatte en çok 20 istek');

select is((select count(*)::int from audit_events where action in ('device_paired', 'device_revoked', 'pairing_rejected', 'device_first_sync')), 4, 'önemli adımlar denetim kaydında');
select * from finish();
rollback;
