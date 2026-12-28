-- P2.C (ADR-0020): sahiplenme denemeleri, kurtarma, denetim kaydı, politika kapısı.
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
create table tap.r (k text primary key, v jsonb);
grant all on tap.r to authenticated;
create function tap.v(p_k text, p_field text) returns text language sql stable as $$
  select v ->> p_field from tap.r where k = p_k $$;
grant execute on function tap.v(text, text) to authenticated;
create function tap.dev(p_action text, p_nonce text, p_arg text default null) returns jsonb
language sql as $$
  select case p_action
    when 'start' then public.device_api_recovery_start(repeat('A',43), p_nonce, '000123')
    when 'status' then public.device_api_recovery_status(repeat('A',43), p_nonce, p_arg::uuid)
    when 'approve' then public.device_api_local_approval(repeat('A',43), p_nonce, 'recovery', p_arg, 'administrator')
  end $$;

-- a: mevcut (yanlış) sahip · b: cihazı geri isteyen ebeveyn · c: doğrulanmamış · e: yetkili kişi
insert into auth.users (id, email, email_confirmed_at) values
  ('a0000000-0000-0000-0000-000000000001', 'anne@example.test', now()),
  ('b0000000-0000-0000-0000-000000000001', 'b@example.test', now()),
  ('c0000000-0000-0000-0000-000000000001', 'c@example.test', null),
  ('e0000000-0000-0000-0000-000000000001', 'e@example.test', now());

select tap.act_as('b0000000-0000-0000-0000-000000000001');
insert into r values ('fam_b', create_family('Aile B'));
reset role;
select tap.act_as('a0000000-0000-0000-0000-000000000001');
insert into r values ('fam', create_family('Aile A'));
insert into children (family_id, display_name) values (tap.v('fam', 'family_id')::uuid, 'Gizli Çocuk');
reset role;
insert into r values ('s', device_api_pairing_start(repeat('A',43), 'n1', repeat('A',87), '000123', 'PC', 'windows', '0.1.0', 'ip'));
select tap.act_as('a0000000-0000-0000-0000-000000000001');
insert into r values ('c', claim_pairing_code(tap.v('fam', 'family_id')::uuid, tap.v('s', 'code')));
reset role;
select is(device_api_local_approval(repeat('A',43), 'n2', 'pairing', tap.v('c', 'approval_key'), 'standard') ->> 'ok', 'true', 'cihazda onay');
select tap.act_as('a0000000-0000-0000-0000-000000000001');
insert into r values ('a', approve_pairing(tap.v('c', 'request_id')::uuid, (select id from children), 'PC'));
reset role;
select matches(tap.v('a', 'recovery_key'), '^[2-9A-HJ-NP-Z]{20}$', 'kurtarma anahtarı sahibine bir kez döner');
select is((select count(*)::int from private.device_recovery_keys k where row_to_json(k)::text like '%' || tap.v('a', 'recovery_key') || '%'), 0, 'kurtarma anahtarının kendisi saklanmaz');
insert into device_policy_assignments (device_id, family_id, version, rules) select id, family_id, 1, '{"a":1}' from devices;

-- ── Beş yanlış onaydan sonra istek kapanır ──
insert into r values ('s2', device_api_pairing_start(repeat('B',43), 'n1', repeat('B',87), '000001', 'PC', 'windows', '0.1.0', 'ip'));
select tap.act_as('a0000000-0000-0000-0000-000000000001');
insert into r values ('c2', claim_pairing_code(tap.v('fam', 'family_id')::uuid, tap.v('s2', 'code')));
reset role;
select is(device_api_local_approval(repeat('B',43), 'g' || i, 'pairing', 'ZZZZZZZZZZZZZZZZ', 'standard') ->> 'error', 'wrong_approval', 'yanlış anahtar ' || i) from generate_series(1, 5) i;
select is(device_api_local_approval(repeat('B',43), 'g6', 'pairing', tap.v('c2', 'approval_key'), 'standard') ->> 'error', 'pairing_closed', 'beş yanlıştan sonra doğru anahtar da geçmez');

-- ── Başvuru: kod tek başına hiçbir şeyi değiştirmez ──
select is(device_api_recovery_start(repeat('Q',43), 'n1', '000123') ->> 'error', 'device_revoked', 'eşleşmemiş anahtar kurtarma açamaz');
insert into r values ('rs', tap.dev('start', 'r1'));
select is(tap.dev('status', 'r2', tap.v('rs', 'recovery_id')) ->> 'status', 'pending', 'cihaz başvuruyu görür');
select is(device_api_recovery_status(repeat('B',43), 'r3', tap.v('rs', 'recovery_id')::uuid) ->> 'error', 'unknown_recovery', 'başka cihaz başvuruyu göremez');
select tap.act_as('c0000000-0000-0000-0000-000000000001');
select is(claim_recovery_code(tap.v('rs', 'code')) ->> 'error', 'not_verified_parent', 'doğrulanmamış hesap başvuramaz');
reset role;
select tap.act_as('b0000000-0000-0000-0000-000000000001');
insert into r values ('rc', claim_recovery_code(tap.v('rs', 'code')));
select is(tap.v('rc', 'ok'), 'true', 'doğrulanmış ebeveyn başvuru açar');
select is((select string_agg(k, ',' order by k) from jsonb_object_keys((select v from r where k = 'rc')) k), 'approval_key,check_number,ok,request_id', 'yanıt mevcut aile hakkında bilgi vermez');
select is(claim_recovery_code(tap.v('rs', 'code')) ->> 'error', 'invalid_code', 'kurtarma kodu ikinci kez kullanılamaz');
select is(recover_with_key(tap.v('rc', 'request_id')::uuid, tap.v('a', 'recovery_key')) ->> 'error', 'recovery_closed', 'cihazda onay olmadan doğru anahtar da yetmez');
reset role;
select is((select status from devices), 'active', 'başvuru cihazın bağını değiştirmez');
select is(tap.dev('status', 'r4', tap.v('rs', 'recovery_id')) ->> 'owner_hint', 'b***@example.test', 'cihaz başvuranı maskeli görür');
select is(tap.dev('approve', 'r5', tap.v('c', 'approval_key')) ->> 'error', 'wrong_approval', 'eşleştirme onayı kurtarmada geçmez');
select tap.act_as('a0000000-0000-0000-0000-000000000001');
select is(jsonb_array_length(recovery_overview() -> 'notices'), 0, 'cihazda onaylanmamış başvuru sahibi rahatsız etmez');
reset role;
select is(tap.dev('approve', 'r6', tap.v('rc', 'approval_key')) ->> 'ok', 'true', 'cihazda onaylandı');
select is((select status from devices), 'active', 'fiziksel erişim ve yönetici izni bağı kapatmaz');
select is(tap.dev('start', 'r7') ->> 'error', 'recovery_open', 'inceleme sürerken yeni başvuru açılamaz');

-- ── Sahip görür, itiraz eder; başvuran bilinmez ──
select tap.act_as('a0000000-0000-0000-0000-000000000001');
select is(jsonb_array_length(recovery_overview() -> 'notices'), 1, 'mevcut sahip başvuruyu görür');
select unalike(recovery_overview()::text, '%example%', 'başvuranın kimliği açıklanmaz');
select is(object_recovery(tap.v('rc', 'request_id')::uuid) ->> 'ok', 'true', 'sahip itiraz eder');
select is(recover_with_key(tap.v('rc', 'request_id')::uuid, tap.v('a', 'recovery_key')) ->> 'error', 'not_authorized', 'başkasının başvurusu kullanılamaz');
select throws_ok($$select recovery_decide(gen_random_uuid(), 'a0000000-0000-0000-0000-000000000001', true, 'X-1')$$, '42501', null, 'karar işlevi istemciye kapalı');
reset role;
select tap.act_as('b0000000-0000-0000-0000-000000000001');
select is(object_recovery(tap.v('rc', 'request_id')::uuid) ->> 'error', 'not_authorized', 'başvuran sahip gibi davranamaz');
select is((select count(*)::int from devices) + (select count(*)::int from children) + (select count(*)::int from device_policy_assignments), 0, 'başvuran cihazın verisini göremez');
select is(jsonb_array_length(recovery_overview() -> 'notices'), 0, 'başvurana karşı aile bildirimi düşmez');
reset role;

-- ── Yetkili kişi tanımlı değil: elle karar güvenli kapalı ──
select is((select count(*)::int from private.recovery_operators), 0, 'kurtarma yetkilisi varsayılan olarak yoktur');
select is(recovery_decide(tap.v('rc', 'request_id')::uuid, 'e0000000-0000-0000-0000-000000000001', true, 'X-1') ->> 'error', 'not_authorized', 'listede olmayan kişi karar veremez');
insert into private.recovery_operators (user_id) values
  ('e0000000-0000-0000-0000-000000000001'), ('a0000000-0000-0000-0000-000000000001'), ('b0000000-0000-0000-0000-000000000001');
select is(recovery_decide(tap.v('rc', 'request_id')::uuid, 'b0000000-0000-0000-0000-000000000001', true, 'X-1') ->> 'error', 'not_authorized', 'başvuran kendi kararını veremez');
select is(recovery_decide(tap.v('rc', 'request_id')::uuid, 'a0000000-0000-0000-0000-000000000001', false, 'X-1') ->> 'error', 'not_authorized', 'mevcut aile karar veremez');
select is(recovery_decide(tap.v('rc', 'request_id')::uuid, 'e0000000-0000-0000-0000-000000000001', true, null) ->> 'error', 'reference_required', 'kanıt kaydı olmadan karar yok');
select is(recovery_decide(tap.v('rc', 'request_id')::uuid, 'e0000000-0000-0000-0000-000000000001', true, 'X-1') ->> 'error', 'too_early', 'itiraz süresi dolmadan bağ kapatılamaz');
select is(recovery_decide(tap.v('rc', 'request_id')::uuid, 'e0000000-0000-0000-0000-000000000001', false, 'X-1') ->> 'ok', 'true', 'başvuru reddedildi');
select is((select status from devices), 'active', 'ret sahipliği değiştirmez');
select is(device_api_sync(repeat('A',43), 'y1', '0.1.0') ->> 'ok', 'true', 'cihaz çalışmaya devam eder');
select is(tap.dev('status', 'r8', tap.v('rs', 'recovery_id')) ->> 'status', 'denied', 'cihaz sonucu görür');

-- ── Kurtarma anahtarı: yanlış denemeler, yenileme, başarı ──
insert into r values ('rs2', tap.dev('start', 'q1'));
select tap.act_as('b0000000-0000-0000-0000-000000000001');
insert into r values ('rc2', claim_recovery_code(tap.v('rs2', 'code')));
reset role;
select is(tap.dev('approve', 'q2', tap.v('rc2', 'approval_key')) ->> 'ok', 'true', 'ikinci başvuru onaylandı');
select tap.act_as('a0000000-0000-0000-0000-000000000001');
insert into r values ('rot', rotate_recovery_key((select id from devices)));
reset role;
select tap.act_as('b0000000-0000-0000-0000-000000000001');
select is(rotate_recovery_key(tap.v('a', 'device_id')::uuid) ->> 'error', 'not_authorized', 'başkası anahtar yenileyemez');
select is(recover_with_key(tap.v('rc2', 'request_id')::uuid, tap.v('a', 'recovery_key')) ->> 'error', 'wrong_recovery_key', 'yenilenen anahtarın eskisi geçmez');
reset role;
select is((select status from devices), 'active', 'yanlış anahtar sahipliği değiştirmez');
select tap.act_as('b0000000-0000-0000-0000-000000000001');
select is(recover_with_key(tap.v('rc2', 'request_id')::uuid, lower(tap.v('rot', 'recovery_key'))) ->> 'ok', 'true', 'doğru anahtar eski bağı kapatır');
select is(recover_with_key(tap.v('rc2', 'request_id')::uuid, tap.v('rot', 'recovery_key')) ->> 'error', 'recovery_closed', 'ikinci kez kullanılamaz');
select is((select count(*)::int from devices), 0, 'cihaz başvurana DEVREDİLMEZ');
select is((select count(*)::int from children), 0, 'eski ailenin verisi taşınmaz');
reset role;
select is((select status || ' ' || (family_id = tap.v('fam', 'family_id')::uuid) from devices), 'revoked true', 'eski kayıt eski ailede, iptal edilmiş durur');
select is((select count(*)::int from device_credentials where revoked_at is null), 0, 'eski anahtar iptal edildi');
select is(device_api_sync(repeat('A',43), 'y2', '0.1.0') ->> 'error', 'device_revoked', 'iptal edilen anahtar eşitleyemez');
select is(tap.dev('start', 'y3') ->> 'error', 'device_revoked', 'iptal edilen anahtar kurtarma açamaz');
select is(device_api_pairing_start(repeat('A',43), 'y4', repeat('A',87), '000123', 'PC', 'windows', '0.1.0', 'ip') ->> 'error', 'key_reused', 'iptal edilen anahtarla yeniden sahiplenilemez');
select is(tap.dev('status', 'y5', tap.v('rs2', 'recovery_id')) ->> 'status', 'released', 'cihaz sonucu öğrenir');
select throws_ok($$insert into device_policy_assignments (device_id, family_id, version, rules) select id, family_id, 9, '{}' from devices$$,
  '23514', 'ownership_not_confirmed', 'bağı kapanan cihaza politika atanamaz');

-- ── Beş yanlış kurtarma anahtarı ──
update devices set status = 'active', revoked_at = null, revoked_by = null;
update device_credentials set revoked_at = null;
insert into r values ('key3', jsonb_build_object('k', private.set_recovery_key((select id from devices))));
insert into r values ('rs3', tap.dev('start', 'w1'));
select tap.act_as('b0000000-0000-0000-0000-000000000001');
insert into r values ('rc3', claim_recovery_code(tap.v('rs3', 'code')));
reset role;
select is(tap.dev('approve', 'w2', tap.v('rc3', 'approval_key')) ->> 'ok', 'true', 'üçüncü başvuru onaylandı');
select tap.act_as('b0000000-0000-0000-0000-000000000001');
select recover_with_key(tap.v('rc3', 'request_id')::uuid, 'ZZZZ') from generate_series(1, 5);
select is(recover_with_key(tap.v('rc3', 'request_id')::uuid, tap.v('key3', 'k')) ->> 'error', 'rate_limited', 'beş yanlıştan sonra doğru anahtar da geçmez');
select is(withdraw_recovery(tap.v('rc3', 'request_id')::uuid) ->> 'ok', 'true', 'başvuru geri çekilir');
reset role;
select is((select status from devices), 'active', 'geri çekme sahipliği değiştirmez');

-- ── Yetkili karar: bekleme süresinden sonra yalnız bağı kapatır ──
insert into r values ('rs4', tap.dev('start', 'z1'));
select tap.act_as('b0000000-0000-0000-0000-000000000001');
insert into r values ('rc4', claim_recovery_code(tap.v('rs4', 'code')));
reset role;
select is(tap.dev('approve', 'z2', tap.v('rc4', 'approval_key')) ->> 'ok', 'true', 'dördüncü başvuru onaylandı');
update private.recovery_requests set decidable_at = now() - interval '1 second' where status = 'reviewing';
select is(recovery_decide(tap.v('rc4', 'request_id')::uuid, 'e0000000-0000-0000-0000-000000000001', true, 'X-2') ->> 'ok', 'true', 'yetkili kişi bağı kapatır');
select is((select status || ' ' || (family_id = tap.v('fam', 'family_id')::uuid) from devices), 'revoked true', 'karar da devretmez');

-- ── Denetim kaydı ──
select is((select count(distinct event)::int from private.recovery_log where event in
  ('claimed', 'local_approval_given', 'local_approval_wrong', 'objected', 'denied', 'recovery_key_wrong',
   'released_by_key', 'withdrawn', 'released_by_operator')), 9, 'her kurtarma adımı günlükte');
select is((select count(distinct action)::int from audit_events where family_id = tap.v('fam', 'family_id')::uuid and action in
  ('recovery_requested', 'recovery_objected', 'recovery_denied', 'device_released_by_recovery', 'recovery_key_rotated')), 5, 'mevcut aile önemli adımları görür');
select is((select count(*)::int from audit_events where actor_type = 'recovery' and actor_id is not null), 0, 'aile kaydı başvuranı açıklamaz');
select is((select count(*)::int from private.recovery_log l where row_to_json(l)::text like '%' || tap.v('rot', 'recovery_key') || '%'), 0, 'günlükte anahtar yok');
select * from finish();
rollback;
