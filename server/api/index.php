<?php
// OpenView accounts, settings sync and the PC-to-phone relay for shared hosting.
// It answers the same requests the app already makes, so only the app's address changes.
// Kept to PHP 7.2, which some shared hosts still run. The parts are in lib.php.
declare(strict_types=1);

require __DIR__ . '/lib.php';
set_exception_handler(function (Throwable $e): void {
    error_log('OpenView: ' . $e);
    http_response_code(500);
    header('Content-Type: application/json');
    echo json_encode(['msg' => 'The account server had a problem. Try again later.', 'error_code' => '']);
});
register_shutdown_function('send_later');

$config_path = getenv('OPENVIEW_CONFIG') ?: dirname(__DIR__, 2) . '/openview-config.php';
$config = require $config_path;
$db = new PDO($config['dsn'], $config['db_user'] ?? null, $config['db_password'] ?? null, [
    PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
    PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC,
]);
upgrade();

$method = $_SERVER['REQUEST_METHOD'];
$uri = parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH);
if (!preg_match('#/(auth|rest)/v1/(.+)$#', $uri, $m)) {
    fail('Not found', 404);
}
[, $area, $what] = $m;
$raw = file_get_contents('php://input', false, null, 0, 2 << 20);
$body = json_decode($raw ?: '[]', true) ?: [];
$q = $_GET;

/** What to remember of the app that started a sign-in, until the browser comes back. */
function started(array $q, array $body): array {
    return ['redirect' => loopback((string) ($q['redirect_to'] ?? '')), 'challenge' => (string) ($body['code_challenge'] ?? '')];
}

if ($area === 'auth') {
    $in_browser = in_array($what, ['verify', 'step', 'adult', 'confirm', 'undo'], true) || strpos($what, 'callback/') === 0;
    tidy();
    if ($what === 'settings') {
        out(['external' => ['google' => $config['google_id'] !== '', 'github' => $config['github_id'] !== ''], 'mfa' => true, 'accounts' => 2]);
    }
    if ($what === 'signup' && $method === 'POST') {
        $email = clean_email((string) ($body['email'] ?? ''));
        $password = (string) ($body['password'] ?? '');
        $data = started($q, $body);
        if (!isset($body['birth'])) {
            fail('Update OpenView to create an account.', 400, 'update_required');
        }
        if (($body['terms'] ?? false) !== true) {
            fail('Accept the terms of use to create an account.', 400, 'terms_required');
        }
        check_new_password($password, $email);
        $problem = age_problem((string) $body['birth'], $email);
        if ($problem !== null) {
            fail($problem, 400, 'age');
        }
        $user = user_by('email', $email);
        spend_mail($email, $user['id'] ?? null);
        $hash = hash_password($password);
        // The answer is the same whether or not the address has an account. Nothing but the
        // link is stored before the address is proved.
        if ($user && $user['confirmed']) {
            post_mail($email, 'You already have an OpenView account', "Somebody, perhaps you, tried to create an OpenView account with this address. It already has one.\n\nIn OpenView press Sign in, or Forgot password.\n");
        } else {
            send_link($email, 'Confirm your OpenView account', 'Press this link on the computer where OpenView is open:', make_token('join', null, 1800, $data + ['email' => $email, 'hash' => $hash]));
        }
        out(['user' => null]);
    }
    if ($what === 'recover' && $method === 'POST') {
        $email = clean_email((string) ($body['email'] ?? ''));
        $data = started($q, $body);
        $user = user_by('email', $email);
        spend_mail($email, $user['id'] ?? null);
        if ($user) {
            send_link($email, 'Reset your OpenView password', 'Press this link on the computer where OpenView is open, then type a new password. It works once, for 30 minutes:', make_token('mail', $user['id'], 1800, $data + ['reset' => true]));
        }
        out([]);
    }
    // A sign-in code by mail. The ticket belongs to whoever asked, so nobody can use up
    // another person's tries.
    if ($what === 'otp' && $method === 'POST') {
        $email = clean_email((string) ($body['email'] ?? ''));
        $user = user_by('email', $email);
        spend_mail($email, $user['id'] ?? null);
        $good = $user && $user['confirmed'] && !$user['totp_on'];
        // Somebody is guessing at this address: longer codes, rather than a lock.
        $long = counted('guess|' . $email, DAY) >= 20 ? 10 : 6;
        $code = '';
        while (strlen($code) < $long) {
            $code .= random_int(0, 9);
        }
        $ticket = make_token('otp', $good ? $user['id'] : null, 900, ['email' => $email, 'code' => short_hash("otp|$email", $code)]);
        if ($good) {
            post_mail($email, 'Your OpenView sign-in code', "Type this code in OpenView to sign in:\n\n$code\n\nIt works once, for 15 minutes. Never give it to anyone. Did not ask for it? Ignore this mail.\n");
        } elseif ($user && $user['totp_on']) {
            post_mail($email, 'Signing in to OpenView', "Your account uses an authenticator app, so codes by mail are off. Sign in with your password and the code from that app. Did not ask for this? Ignore this mail.\n");
        }
        out(['ticket' => $ticket]);
    }
    if ($what === 'verify') {
        $token = (string) ($q['token'] ?? '');
        $t = take_token('join', $token);
        if ($t) {
            $user = user_by('email', $t['data']['email']);
            if ($user && $user['confirmed']) {
                fail('This address already has an account. Sign in with it in OpenView.');
            }
            back(new_user($t['data']['email'], $t['data']['hash']), $t['data']);
        }
        $t = take_token('mail', $token) ?? fail('This link has been used or is too old.');
        if (!empty($t['data']['reset'])) {
            // The password of an account that nobody had proved may be a stranger's.
            run('UPDATE users SET password_hash = NULL WHERE id = ? AND confirmed = 0', [$t['user_id']]);
        }
        run('UPDATE users SET confirmed = 1 WHERE id = ?', [$t['user_id']]);
        finish(user_by('id', $t['user_id']), $t['data'], true);
    }
    if ($what === 'step' && $method === 'POST') {
        $t = take_token('ticket', (string) ($_POST['token'] ?? '')) ?? fail('Start the sign-in again.');
        $user = user_by('id', $t['user_id']);
        if (!second_step($user, (string) ($_POST['totp'] ?? ''))) {
            ask_code($user, $t['data'], 'That code is wrong.');
        }
        back($user, $t['data']);
    }
    if ($what === 'adult' && $method === 'POST') {
        $t = take_token('adult', (string) ($_POST['token'] ?? '')) ?? fail('Start the sign-in again.');
        if (($_POST['terms'] ?? '') !== '1') {
            ask_age($t['data'], 'Accept the terms of use to create an account.');
        }
        $problem = age_problem((string) ($_POST['birth'] ?? ''), $t['data']['email']);
        if ($problem !== null) {
            ask_age($t['data'], $problem);
        }
        finish(new_user($t['data']['email'], null), $t['data'], false);
    }
    // The link in the mail to a new address: the password once more, then the change.
    if ($what === 'confirm') {
        $token = (string) ($_POST['token'] ?? $q['token'] ?? '');
        $t = find_token('newmail', $token) ?? fail('This link has been used or is too old.');
        $user = user_by('id', $t['user_id']);
        if (!$user || $user['email'] !== $t['data']['from']) {
            fail('This link has been used or is too old.');
        }
        $shown = isset($t['data']['shown']);
        $ask = form('confirm', $token, $shown
            ? '<label>Type the 8-digit number OpenView shows<input name="answer" inputmode="numeric" required autofocus></label>'
            : '<label>Your OpenView password<input type="password" name="answer" autocomplete="current-password" required autofocus></label>', 'Change my address', $method === 'POST' ? 'That is wrong.' : '');
        $ask = '<h1>Change your address</h1><p>New address: ' . html($t['data']['email']) . '</p><p>This signs out every device.</p>' . $ask;
        if ($method !== 'POST') {
            page($ask);
        }
        $try = spend('confirm|' . $user['id'], [[5, 900], [20, DAY]]);
        $answer = (string) ($_POST['answer'] ?? '');
        if (!($shown ? hash_equals($t['data']['shown'], short_hash('shown|' . $user['id'], (string) preg_replace('/\D+/', '', $answer))) : right_password($user, $answer))) {
            page($ask);
        }
        refund([$try]);
        take_token('newmail', $token) ?? fail('This link has been used or is too old.');
        $taken = user_by('email', $t['data']['email']);
        if ($taken && $taken['confirmed']) {
            fail('That address cannot be used.');
        }
        // A sign-up of the earlier release that was never proved does not stand in the way.
        run('DELETE FROM users WHERE email = ? AND confirmed = 0', [$t['data']['email']]);
        $undo = ['email' => $user['email'], 'totp_secret' => $user['totp_secret'], 'totp_on' => (int) $user['totp_on'], 'backup_codes' => $user['backup_codes'], 'mail_step' => (int) security($user['id'])['mail_step']];
        run('UPDATE users SET email = ? WHERE id = ? AND email = ?', [$t['data']['email'], $user['id'], $user['email']]);
        end_sessions($user['id']);
        send_link($user['email'], 'Your OpenView address was changed', 'Your OpenView account now uses another address. Was this not you? This link puts the old address back, for 7 days:', make_token('undo', $user['id'], UNDO_WAIT, $undo), 'undo');
        page('<h1>Address changed</h1><p>Go back to OpenView and sign in with the new address.</p>');
    }
    if ($what === 'undo') {
        $token = (string) ($_POST['token'] ?? $q['token'] ?? '');
        $t = find_token('undo', $token) ?? fail('This link has been used or is too old.');
        if ($method !== 'POST') {
            page('<h1>Put the old address back</h1><p>Your account goes back to ' . html($t['data']['email']) . '. Every device is signed out and the password is removed. Then press Forgot password in OpenView to choose a new one.</p>' . form('undo', $token, '', 'Put it back'));
        }
        $owner = user_by('email', $t['data']['email']);
        if ($owner && $owner['id'] !== $t['user_id']) {
            fail('Another account uses that address now. Write to support.');
        }
        take_token('undo', $token) ?? fail('This link has been used or is too old.');
        $d = $t['data'];
        // Whoever changed the address may also have changed the two-step sign-in.
        run('UPDATE users SET email = ?, password_hash = NULL, totp_secret = ?, totp_on = ?, backup_codes = ? WHERE id = ?', [$d['email'], $d['totp_secret'], $d['totp_on'], $d['backup_codes'], $t['user_id']]);
        set_security($t['user_id'], 'mail_step', $d['mail_step']);
        set_security($t['user_id'], 'delete_at', 0);
        end_sessions($t['user_id']);
        run('DELETE FROM tokens WHERE user_id = ?', [$t['user_id']]);
        page('<h1>Done</h1><p>The old address is back. In OpenView press Forgot password and choose a new password.</p>');
    }
    if ($what === 'token' && $method === 'POST') {
        $grant = $q['grant_type'] ?? '';
        if ($grant === 'password') {
            $email = strtolower(trim((string) ($body['email'] ?? '')));
            $user = user_by('email', $email);
            $wait = 'Too many tries. Wait 15 minutes.';
            $tries = [
                spend('sign|' . address(), [[60, 900]], $wait),
                spend('sign|' . $email . '|' . address(), [[10, 900]], $wait),
            ];
            if (!familiar($user['id'] ?? null)) {
                // Strangers together. A network that has signed in before is not held up by them,
                // and neither is a code by mail or a reset link.
                $tries[] = spend('sign|' . $email, [[100, 3600]], 'Too many tries on this account. Sign in with a code by mail, or press Forgot password.');
            }
            if (!right_password($user, (string) ($body['password'] ?? ''))) {
                fail('Wrong email or password.', 400);
            }
            refund($tries);
            if (!$user['confirmed']) {
                fail('Press the link in the confirmation mail first.');
            }
            need_second_step($user, $body);
            session($user, 'password');
        }
        if ($grant === 'otp') {
            $ticket = (string) ($body['ticket'] ?? '');
            $t = find_token('otp', $ticket) ?? fail('That code is too old. Ask for a new one.');
            $email = $t['data']['email'];
            $tries = [
                spend('otp|' . $t['hash'], [[5, 900]], 'Too many wrong codes. Ask for a new one.'),
                spend('otp|' . $email . '|' . address(), [[10, 900]]),
                spend('otp|' . address(), [[60, 900]]),
            ];
            $code = (string) preg_replace('/\D+/', '', (string) ($body['code'] ?? ''));
            if (!hash_equals($t['data']['code'], short_hash("otp|$email", $code)) || $t['user_id'] === null) {
                count_try('guess|' . $email);
                fail('That code is wrong.');
            }
            refund($tries);
            take_token('otp', $ticket) ?? fail('That code has been used.');
            $user = user_by('id', $t['user_id']);
            if (!$user || $user['email'] !== $email || $user['totp_on']) {
                fail('Codes by mail are off for this account. Use your password and authenticator app.');
            }
            session($user, 'mail code');
        }
        if ($grant === 'refresh_token') {
            $t = take_token('refresh', (string) ($body['refresh_token'] ?? '')) ?? fail('Sign in again.', 401);
            $user = user_by('id', $t['user_id']) ?? fail('Sign in again.', 401);
            run('DELETE FROM tokens WHERE family = ?', [$t['family']]);
            $s = one('SELECT created FROM sessions WHERE family = ?', [$t['family']]);
            if (!$s) {
                // Signed in with the earlier release, whose tokens were good for 60 days.
                $s = ['created' => (int) $t['expires'] - 60 * DAY];
                run('INSERT INTO sessions (family, user_id, created, seen) VALUES (?, ?, ?, ?)', [$t['family'], $user['id'], $s['created'], time()]);
            }
            if ((int) $s['created'] + LONGEST <= time()) {
                fail('Sign in again.', 401);
            }
            run('UPDATE sessions SET seen = ? WHERE family = ?', [time(), $t['family']]);
            tokens_out($user, $t['family'], (int) $s['created']);
        }
        if ($grant === 'pkce') {
            $t = take_token('code', (string) ($body['auth_code'] ?? '')) ?? fail('Start the sign-in again.');
            $seen = rtrim(strtr(base64_encode(hash('sha256', (string) ($body['code_verifier'] ?? ''), true)), '+/', '-_'), '=');
            if (!hash_equals((string) $t['data']['challenge'], $seen)) {
                fail('Start the sign-in again.');
            }
            session(user_by('id', $t['user_id']), $t['data']['how'] ?? 'link');
        }
        if ($grant === 'id_token') {
            $user = user_by('email', google_email((string) ($body['id_token'] ?? ''), (string) ($body['nonce'] ?? '')));
            if (!$user || !$user['confirmed']) {
                fail('Create the account in your browser first.', 403, 'signup_required');
            }
            need_second_step($user, $body);
            session($user, 'google');
        }
        fail('Unknown request');
    }
    if ($what === 'authorize') {
        $provider = $q['provider'] ?? '';
        if (!in_array($provider, ['google', 'github'], true) || $config["{$provider}_id"] === '') {
            fail('That sign-in is not switched on.');
        }
        // A phone only reads the Google client ID from this answer, with no return address.
        $data = ['redirect' => isset($q['redirect_to']) ? loopback((string) $q['redirect_to']) : '', 'challenge' => (string) ($q['code_challenge'] ?? ''), 'provider' => $provider];
        $state = $data['redirect'] === '' ? 'none' : make_token('state', null, 600, $data);
        if ($state !== 'none') {
            // The same browser must come back.
            setcookie('ov_state', $state, time() + 600, '/; SameSite=Lax', '', strpos($config['url'], 'https') === 0, true);
        }
        $ask = ['client_id' => $config["{$provider}_id"], 'redirect_uri' => "{$config['url']}/auth/v1/callback/$provider", 'state' => $state];
        $url = $provider === 'google'
            ? 'https://accounts.google.com/o/oauth2/v2/auth?' . http_build_query($ask + ['response_type' => 'code', 'scope' => 'openid email', 'prompt' => 'select_account'])
            : 'https://github.com/login/oauth/authorize?' . http_build_query($ask + ['scope' => 'user:email']);
        header('Location: ' . $url);
        exit;
    }
    if (preg_match('#^callback/(google|github)$#', $what, $c)) {
        $provider = $c[1];
        $state = (string) ($q['state'] ?? '');
        if (!hash_equals($state, (string) ($_COOKIE['ov_state'] ?? ''))) {
            fail('Start the sign-in again.');
        }
        $t = take_token('state', $state) ?? fail('Start the sign-in again.');
        if ($t['data']['provider'] !== $provider) {
            fail('Start the sign-in again.');
        }
        $form = ['client_id' => $config["{$provider}_id"], 'client_secret' => $config["{$provider}_secret"], 'code' => (string) ($q['code'] ?? ''), 'redirect_uri' => "{$config['url']}/auth/v1/callback/$provider"];
        if ($provider === 'google') {
            $got = fetch('https://oauth2.googleapis.com/token', $form + ['grant_type' => 'authorization_code']);
            $email = google_email((string) ($got['id_token'] ?? ''), null);
        } else {
            $got = fetch('https://github.com/login/oauth/access_token', $form);
            $list = fetch('https://api.github.com/user/emails', null, ['Authorization: Bearer ' . ($got['access_token'] ?? '')]);
            $main = array_values(array_filter($list, function ($e) {
                return is_array($e) && !empty($e['primary']) && !empty($e['verified']);
            }));
            $email = clean_email((string) ($main[0]['email'] ?? fail('GitHub gave no confirmed email address.', 401)));
        }
        $user = user_by('email', $email);
        $data = ['how' => $provider, 'email' => $email] + $t['data'];
        if (!$user || !$user['confirmed']) {
            ask_age($data);
        }
        finish($user, $data, false);
    }
}

// Everything below needs a signed-in account.
$bearer = $_SERVER['HTTP_AUTHORIZATION'] ?? $_SERVER['REDIRECT_HTTP_AUTHORIZATION'] ?? '';
$token = find_token('access', preg_replace('/^Bearer\s+/i', '', $bearer)) ?? fail('Sign in again.', 401);
$user = user_by('id', $token['user_id']) ?? fail('Sign in again.', 401);
$id = $user['id'];

if ($area === 'auth') {
    if ($what === 'logout') {
        if (($q['scope'] ?? '') === 'global') {
            end_sessions($id);
            out([]);
        }
        run('DELETE FROM tokens WHERE family = ?', [$token['family']]);
        run('DELETE FROM sessions WHERE family = ?', [$token['family']]);
        out([]);
    }
    if ($what === 'user' && $method === 'GET') {
        out([
            'id' => $id,
            'email' => $user['email'],
            'password' => $user['password_hash'] !== null,
            'step' => step_of($user),
            'recent' => array_map(function ($r) {
                return ['at' => (int) $r['at'], 'how' => $r['how'], 'device' => $r['label'], 'place' => $r['place']];
            }, run('SELECT * FROM signins WHERE user_id = ? ORDER BY at DESC LIMIT 10', [$id])->fetchAll()),
        ]);
    }
    if ($what === 'proof' && $method === 'POST') {
        mail_code($user, 'proof', $token['family']);
        out([]);
    }
    if ($what === 'user' && $method === 'PUT') {
        $password = (string) ($body['password'] ?? '');
        check_new_password($password, $user['email']);
        $s = one('SELECT created FROM sessions WHERE family = ?', [$token['family']]);
        if (!$s || (int) $s['created'] < time() - FRESH) {
            if (isset($body['current'])) {
                $try = spend('sign|' . $id . '|own', [[8, 60], [20, DAY]]);
                if (!right_password($user, (string) $body['current'])) {
                    fail('Your password now is not right.', 403, 'password_required');
                }
                refund([$try]);
            } elseif (isset($body['proof'])) {
                need_proof($user, $token['family'], $body, false);
            } else {
                fail('Sign out, sign in again and change the password within 15 minutes.', 403, 'password_required');
            }
        }
        run('UPDATE users SET password_hash = ? WHERE id = ?', [hash_password($password), $id]);
        // Every other sign-in ends.
        end_sessions($id, $token['family']);
        notice($user['email'], 'The password was changed');
        out(['id' => $id, 'email' => $user['email']]);
    }
    if ($what === 'email' && $method === 'POST') {
        $email = clean_email((string) ($body['email'] ?? ''));
        if ($email === $user['email']) {
            fail('That is your address already.');
        }
        need_proof($user, $token['family'], $body);
        spend_mail($email, null);
        $data = ['from' => $user['email'], 'email' => $email];
        $shown = null;
        if ($user['password_hash'] === null) {
            // Nothing to type on the page but this, so a wrong address cannot take the account.
            $shown = str_pad((string) random_int(0, 99999999), 8, '0', STR_PAD_LEFT);
            $data['shown'] = short_hash('shown|' . $id, $shown);
        }
        run("DELETE FROM tokens WHERE user_id = ? AND kind = 'newmail'", [$id]);
        // The answer is the same for an address that is taken.
        $taken = user_by('email', $email);
        if (!$taken || !$taken['confirmed']) {
            send_link($email, 'Confirm your new OpenView address', 'Press this link to use this address for your OpenView account. It works for 30 minutes:', make_token('newmail', $id, 1800, $data), 'confirm');
        }
        out(['number' => $shown]);
    }
    if ($what === 'delete' && $method === 'POST') {
        need_proof($user, $token['family'], $body);
        set_security($id, 'delete_at', time() + DELETE_WAIT);
        end_sessions($id);
        notice($user['email'], 'The account will be deleted on ' . gmdate('j F Y', time() + DELETE_WAIT) . '. Sign in before then to keep it');
        out([]);
    }
    if ($what === 'factors' && $method === 'GET') {
        out(['on' => (bool) $user['totp_on'], 'step' => step_of($user)]);
    }
    if ($what === 'factors' && $method === 'POST') {
        if ($user['totp_on']) {
            fail('Two-step sign-in is already on.');
        }
        need_proof($user, $token['family'], $body);
        $key = random_bytes(20);
        $secret = b32($key);
        run('UPDATE users SET totp_secret = ? WHERE id = ?', [seal($key, $id), $id]);
        out(['secret' => $secret, 'uri' => 'otpauth://totp/OpenView:' . rawurlencode($user['email']) . "?secret=$secret&issuer=OpenView"]);
    }
    if ($what === 'factors/verify' && $method === 'POST') {
        $try = spend('step|' . $id, [[8, 60], [20, DAY], [60, 7 * DAY]], 'Too many wrong codes. Wait, then try again.');
        if (!$user['totp_secret'] || $user['totp_on'] || !right_totp($user, (string) preg_replace('/\D+/', '', (string) ($body['code'] ?? '')))) {
            fail('That code is wrong.');
        }
        refund([$try]);
        $codes = new_backup($id);
        run('UPDATE users SET totp_on = 1 WHERE id = ?', [$id]);
        set_security($id, 'mail_step', 0);
        notice($user['email'], 'Two-step sign-in with an authenticator app was switched on');
        out(['backup_codes' => $codes]);
    }
    // Two-step sign-in with codes by mail.
    if ($what === 'factors/mail' && $method === 'POST') {
        if (step_of($user) !== '') {
            fail('Two-step sign-in is already on.');
        }
        need_proof($user, $token['family'], $body);
        $codes = new_backup($id);
        set_security($id, 'mail_step', 1);
        notice($user['email'], 'Two-step sign-in with codes by mail was switched on');
        out(['backup_codes' => $codes]);
    }
    if ($what === 'factors/remove' && $method === 'POST') {
        if (step_of($user) === 'mail') {
            need_proof($user, $token['family'], $body);
        } elseif (!$user['totp_on'] || !second_step($user, (string) ($body['code'] ?? ''))) {
            fail('That code is wrong.');
        }
        run('UPDATE users SET totp_on = 0, totp_secret = NULL, backup_codes = NULL WHERE id = ?', [$id]);
        set_security($id, 'mail_step', 0);
        notice($user['email'], 'Two-step sign-in was switched off');
        out([]);
    }
    fail('Not found', 404);
}

if ($what === 'rpc/server_now') {
    out(now_text());
}
$columns = ['settings' => ['data', 'updated_at'], 'relay' => ['want', 'want_at', 'live', 'live_at', 'hist', 'hist_at']];
if (!isset($columns[$what])) {
    fail('Not found', 404);
}
function row_out(string $table, string $id, array $wanted): void {
    $row = one("SELECT * FROM $table WHERE user_id = ?", [$id]);
    if (!$row) {
        out([]);
    }
    $answer = [];
    foreach ($wanted as $c) {
        $answer[$c] = in_array($c, ['data', 'want', 'live', 'hist'], true) ? json_decode($row[$c] ?? 'null') : $row[$c];
    }
    out([$answer]);
}
if ($method === 'GET') {
    $wanted = array_values(array_intersect($columns[$what], explode(',', (string) ($q['select'] ?? ''))));
    row_out($what, $id, $wanted);
}
if ($method === 'POST') {
    $set = [];
    $given = json_decode($raw ?: '{}');
    foreach ($columns[$what] as $c) {
        if (!property_exists($given, $c)) {
            continue;
        }
        if (substr($c, -3) === '_at') {
            $set[$c] = now_text();
        } else {
            $set[$c] = json_encode($given->$c);
        }
    }
    if ($what === 'settings') {
        $set['updated_at'] = now_text();
    }
    if (!one("SELECT user_id FROM $what WHERE user_id = ?", [$id])) {
        run("INSERT INTO $what (user_id) VALUES (?)", [$id]);
    }
    if ($set) {
        $pairs = implode(', ', array_map(function ($c) {
            return "$c = ?";
        }, array_keys($set)));
        run("UPDATE $what SET $pairs WHERE user_id = ?", array_merge(array_values($set), [$id]));
    }
    row_out($what, $id, $columns[$what]);
}
fail('Not found', 404);
