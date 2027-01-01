<?php
// OpenView accounts, settings sync and the PC-to-phone relay for shared hosting.
// It answers the same requests the app already makes, so only the app's address changes.
// Kept to PHP 7.2, which some shared hosts still run.
declare(strict_types=1);

$path = getenv('OPENVIEW_CONFIG') ?: dirname(__DIR__, 2) . '/openview-config.php';
$config = require $path;
$db = new PDO($config['dsn'], $config['db_user'] ?? null, $config['db_password'] ?? null, [
    PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION,
    PDO::ATTR_DEFAULT_FETCH_MODE => PDO::FETCH_ASSOC,
]);

function out($body, int $status = 200): void {
    http_response_code($status);
    header('Content-Type: application/json');
    header('Cache-Control: no-store');
    echo json_encode($body);
    exit;
}
function fail(string $msg, int $status = 400, string $code = ''): void {
    out(['msg' => $msg, 'error_code' => $code], $status);
}
function run(string $sql, array $args = []): PDOStatement {
    global $db;
    $s = $db->prepare($sql);
    $s->execute($args);
    return $s;
}
function one(string $sql, array $args = []): ?array {
    return run($sql, $args)->fetch() ?: null;
}
function random(int $bytes = 32): string {
    return bin2hex(random_bytes($bytes));
}
function now_text(): string {
    return (new DateTime('now', new DateTimeZone('UTC')))->format('Y-m-d\TH:i:s.uP');
}
/** Only hashes of secrets are stored. */
function make_token(string $kind, ?string $user, int $seconds, array $data = [], string $family = ''): string {
    $token = random();
    run('INSERT INTO tokens (hash, user_id, kind, family, data, expires) VALUES (?, ?, ?, ?, ?, ?)',
        [hash('sha256', $token), $user, $kind, $family, json_encode($data), time() + $seconds]);
    return $token;
}
function find_token(string $kind, string $token): ?array {
    $row = one('SELECT * FROM tokens WHERE hash = ? AND kind = ? AND expires > ?', [hash('sha256', $token), $kind, time()]);
    if ($row) {
        $row['data'] = json_decode($row['data'] ?? '[]', true);
    }
    return $row;
}
/** Good for one use. */
function take_token(string $kind, string $token): ?array {
    $row = find_token($kind, $token);
    if ($row && run('DELETE FROM tokens WHERE hash = ?', [$row['hash']])->rowCount() !== 1) {
        return null;
    }
    return $row;
}
function session(array $user): void {
    $family = random(16);
    run('DELETE FROM tokens WHERE expires <= ?', [time()]);
    out([
        'access_token' => make_token('access', $user['id'], 3600, [], $family),
        'refresh_token' => make_token('refresh', $user['id'], 60 * 86400, [], $family),
        'user' => ['id' => $user['id'], 'email' => $user['email']],
    ]);
}
/** Ten wrong tries in a quarter of an hour, per name and per address. */
function slow_down(string $name): void {
    foreach ([$name, $_SERVER['REMOTE_ADDR'] ?? ''] as $who) {
        $n = one('SELECT COUNT(*) AS n FROM attempts WHERE who = ? AND at > ?', [hash('sha256', $who), time() - 900]);
        if ((int) $n['n'] >= 10) {
            fail('Too many tries. Wait 15 minutes.', 429);
        }
    }
}
function missed(string $name): void {
    foreach ([$name, $_SERVER['REMOTE_ADDR'] ?? ''] as $who) {
        run('INSERT INTO attempts (who, at) VALUES (?, ?)', [hash('sha256', $who), time()]);
    }
}

// Two-step codes (RFC 6238), as authenticator apps make them.
const B32 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
function totp(string $secret, int $step): string {
    $bits = '';
    foreach (str_split($secret) as $c) {
        $bits .= str_pad(decbin(strpos(B32, $c)), 5, '0', STR_PAD_LEFT);
    }
    $key = '';
    foreach (str_split($bits, 8) as $b) {
        if (strlen($b) === 8) {
            $key .= chr(bindec($b));
        }
    }
    $mac = hash_hmac('sha1', pack('J', $step), $key, true);
    $at = ord($mac[19]) & 15;
    $num = unpack('N', substr($mac, $at, 4))[1] & 0x7fffffff;
    return str_pad((string) ($num % 1000000), 6, '0', STR_PAD_LEFT);
}
/** A current code (each usable once) or an unused backup code. */
function second_step(array $user, string $code): bool {
    $code = strtolower(preg_replace('/\s+/', '', $code));
    $step = intdiv(time(), 30);
    foreach ([$step - 1, $step, $step + 1] as $s) {
        if ($s > (int) $user['totp_used'] && hash_equals(totp($user['totp_secret'], $s), $code)) {
            run('UPDATE users SET totp_used = ? WHERE id = ?', [$s, $user['id']]);
            return true;
        }
    }
    $backup = json_decode($user['backup_codes'] ?? '[]', true) ?: [];
    $at = array_search(hash('sha256', $code), $backup, true);
    if ($at === false) {
        return false;
    }
    unset($backup[$at]);
    run('UPDATE users SET backup_codes = ? WHERE id = ?', [json_encode(array_values($backup)), $user['id']]);
    return true;
}
function need_second_step(array $user, array $body): void {
    if (!$user['totp_on']) {
        return;
    }
    $code = (string) ($body['totp'] ?? '');
    if ($code === '') {
        fail('Type the 6-digit code from your authenticator app.', 401, 'mfa_required');
    }
    slow_down($user['email']);
    if (!second_step($user, $code)) {
        missed($user['email']);
        fail('That code is wrong.', 401, 'mfa_required');
    }
}

/** The app listens on this computer only, so nothing else may receive a sign-in code. */
function loopback(string $url): string {
    if ($url !== 'http://127.0.0.1:53682/callback') {
        fail('Unknown return address.');
    }
    return $url;
}
function back(array $user, array $data): void {
    $code = make_token('code', $user['id'], 300, ['challenge' => $data['challenge']]);
    header('Location: ' . $data['redirect'] . '?code=' . $code);
    exit;
}
/** A page asking for the two-step code before the browser goes back to the app. */
function ask_code(array $user, array $data, string $wrong = ''): void {
    $ticket = make_token('ticket', $user['id'], 600, $data);
    header('Content-Type: text/html; charset=utf-8');
    header('Cache-Control: no-store');
    echo '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><title>OpenView</title>'
        . '<style>body{font:16px system-ui;background:#111418;color:#e3e7ec;display:grid;place-items:center;height:90vh;margin:0}'
        . 'input,button{font:inherit;border:0;border-radius:10px;padding:12px;margin:4px 0;width:240px;box-sizing:border-box;display:block}'
        . 'button{background:#5b8def;color:#0b1220}</style>'
        . '<form method="post" action="step"><p>Type the code from your authenticator app.</p><p>' . htmlspecialchars($wrong) . '</p>'
        . '<input type="hidden" name="ticket" value="' . $ticket . '"><input name="totp" inputmode="numeric" autocomplete="one-time-code" autofocus>'
        . '<button>Continue</button></form>';
    exit;
}
function finish(array $user, array $data): void {
    if ($user['totp_on']) {
        ask_code($user, $data);
    }
    back($user, $data);
}

function send_link(string $email, string $subject, string $text, string $token): void {
    global $config;
    $body = $text . "\n\n" . $config['url'] . '/auth/v1/verify?token=' . $token . "\n\nDid not ask for this? Ignore this mail.\n";
    if (!empty($config['mail_log'])) {
        file_put_contents($config['mail_log'], $body, FILE_APPEND);
        return;
    }
    mail($email, $subject, $body, "From: OpenView <{$config['mail_from']}>\r\nContent-Type: text/plain; charset=utf-8");
}

/** The account for an address its owner has just proved. */
function proved(string $email): array {
    $email = strtolower($email);
    $user = one('SELECT * FROM users WHERE email = ?', [$email]);
    if (!$user) {
        run('INSERT INTO users (id, email, confirmed) VALUES (?, ?, 1)', [random(16), $email]);
    } elseif (!$user['confirmed']) {
        // Somebody signed up with this address and never proved it: their password goes.
        run('UPDATE users SET confirmed = 1, password_hash = NULL WHERE id = ?', [$user['id']]);
    }
    return one('SELECT * FROM users WHERE email = ?', [$email]);
}

function fetch(string $url, ?array $form = null, array $headers = []): array {
    $c = curl_init($url);
    curl_setopt_array($c, [CURLOPT_RETURNTRANSFER => true, CURLOPT_TIMEOUT => 12, CURLOPT_HTTPHEADER => array_merge(['Accept: application/json', 'User-Agent: OpenView'], $headers)]);
    if ($form !== null) {
        curl_setopt($c, CURLOPT_POSTFIELDS, http_build_query($form));
    }
    $text = curl_exec($c);
    $ok = curl_getinfo($c, CURLINFO_RESPONSE_CODE) < 300;
    curl_close($c);
    return $ok && $text !== false ? (json_decode($text, true) ?: []) : [];
}
/** Google's own check of its ID token, then who it was made for. */
function google_email(string $token, ?string $nonce): string {
    global $config;
    $t = fetch('https://oauth2.googleapis.com/tokeninfo?id_token=' . rawurlencode($token));
    $audiences = array_filter(array_merge([$config['google_id']], $config['google_also']));
    if (!in_array($t['aud'] ?? '', $audiences, true)
        || !in_array($t['iss'] ?? '', ['accounts.google.com', 'https://accounts.google.com'], true)
        || ($t['email_verified'] ?? '') !== 'true' || (int) ($t['exp'] ?? 0) < time()
        || ($nonce !== null && !hash_equals(hash('sha256', $nonce), (string) ($t['nonce'] ?? '')))) {
        fail('Google did not confirm this sign-in.', 401);
    }
    return $t['email'];
}

$method = $_SERVER['REQUEST_METHOD'];
$uri = parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH);
if (!preg_match('#/(auth|rest)/v1/(.+)$#', $uri, $m)) {
    fail('Not found', 404);
}
[, $area, $what] = $m;
$raw = file_get_contents('php://input', false, null, 0, 2 << 20);
$body = json_decode($raw ?: '[]', true) ?: [];
$q = $_GET;

if ($area === 'auth') {
    if ($what === 'settings') {
        out(['external' => ['google' => $config['google_id'] !== '', 'github' => $config['github_id'] !== ''], 'mfa' => true]);
    }
    if ($what === 'signup' && $method === 'POST') {
        $email = strtolower(trim((string) ($body['email'] ?? '')));
        $password = (string) ($body['password'] ?? '');
        if (!filter_var($email, FILTER_VALIDATE_EMAIL) || strlen($email) > 190) {
            fail('That is not an email address.');
        }
        if (strlen($password) < 8) {
            fail('The password needs 8 characters or more.');
        }
        slow_down($email);
        missed($email);
        $redirect = loopback((string) ($q['redirect_to'] ?? ''));
        $user = one('SELECT * FROM users WHERE email = ?', [$email]);
        // The answer is the same whether or not the address has an account.
        if (!$user || !$user['confirmed']) {
            $id = $user['id'] ?? random(16);
            $hash = password_hash($password, PASSWORD_DEFAULT);
            if ($user) {
                run('UPDATE users SET password_hash = ? WHERE id = ?', [$hash, $id]);
                run("DELETE FROM tokens WHERE user_id = ? AND kind = 'mail'", [$id]);
            } else {
                run('INSERT INTO users (id, email, password_hash) VALUES (?, ?, ?)', [$id, $email, $hash]);
            }
            $token = make_token('mail', $id, 1800, ['redirect' => $redirect, 'challenge' => (string) ($body['code_challenge'] ?? '')]);
            send_link($email, 'Confirm your OpenView account', 'Press this link on the computer where OpenView is open:', $token);
        }
        out(['user' => null]);
    }
    if ($what === 'recover' && $method === 'POST') {
        $email = strtolower(trim((string) ($body['email'] ?? '')));
        slow_down($email);
        missed($email);
        $redirect = loopback((string) ($q['redirect_to'] ?? ''));
        $user = one('SELECT * FROM users WHERE email = ?', [$email]);
        if ($user) {
            $token = make_token('mail', $user['id'], 600, ['redirect' => $redirect, 'challenge' => (string) ($body['code_challenge'] ?? '')]);
            send_link($email, 'Reset your OpenView password', 'Press this link on the computer where OpenView is open, then type a new password:', $token);
        }
        out([]);
    }
    if ($what === 'verify') {
        $t = take_token('mail', (string) ($q['token'] ?? '')) ?? fail('This link has been used or is too old.');
        run('UPDATE users SET confirmed = 1 WHERE id = ?', [$t['user_id']]);
        finish(one('SELECT * FROM users WHERE id = ?', [$t['user_id']]), $t['data']);
    }
    if ($what === 'step' && $method === 'POST') {
        $t = take_token('ticket', (string) ($_POST['ticket'] ?? '')) ?? fail('Start the sign-in again.');
        $user = one('SELECT * FROM users WHERE id = ?', [$t['user_id']]);
        slow_down($user['email']);
        if (!second_step($user, (string) ($_POST['totp'] ?? ''))) {
            missed($user['email']);
            ask_code($user, $t['data'], 'That code is wrong.');
        }
        back($user, $t['data']);
    }
    if ($what === 'token' && $method === 'POST') {
        $grant = $q['grant_type'] ?? '';
        if ($grant === 'password') {
            $email = strtolower(trim((string) ($body['email'] ?? '')));
            slow_down($email);
            $user = one('SELECT * FROM users WHERE email = ?', [$email]);
            if (!$user || !$user['password_hash'] || !password_verify((string) ($body['password'] ?? ''), $user['password_hash'])) {
                missed($email);
                fail('Wrong email or password.', 400);
            }
            if (!$user['confirmed']) {
                fail('Press the link in the confirmation mail first.');
            }
            need_second_step($user, $body);
            session($user);
        }
        if ($grant === 'refresh_token') {
            $t = take_token('refresh', (string) ($body['refresh_token'] ?? '')) ?? fail('Sign in again.', 401);
            run('DELETE FROM tokens WHERE family = ?', [$t['family']]);
            session(one('SELECT * FROM users WHERE id = ?', [$t['user_id']]));
        }
        if ($grant === 'pkce') {
            $t = take_token('code', (string) ($body['auth_code'] ?? '')) ?? fail('Start the sign-in again.');
            $seen = rtrim(strtr(base64_encode(hash('sha256', (string) ($body['code_verifier'] ?? ''), true)), '+/', '-_'), '=');
            if (!hash_equals((string) $t['data']['challenge'], $seen)) {
                fail('Start the sign-in again.');
            }
            session(one('SELECT * FROM users WHERE id = ?', [$t['user_id']]));
        }
        if ($grant === 'id_token') {
            $user = proved(google_email((string) ($body['id_token'] ?? ''), (string) ($body['nonce'] ?? '')));
            need_second_step($user, $body);
            session($user);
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
            $email = $main[0]['email'] ?? fail('GitHub gave no confirmed email address.', 401);
        }
        finish(proved($email), $t['data']);
    }
}

// Everything below needs a signed-in account.
$bearer = $_SERVER['HTTP_AUTHORIZATION'] ?? $_SERVER['REDIRECT_HTTP_AUTHORIZATION'] ?? '';
$token = find_token('access', preg_replace('/^Bearer\s+/i', '', $bearer)) ?? fail('Sign in again.', 401);
$user = one('SELECT * FROM users WHERE id = ?', [$token['user_id']]) ?? fail('Sign in again.', 401);
$id = $user['id'];

if ($area === 'auth') {
    if ($what === 'logout') {
        run('DELETE FROM tokens WHERE family = ?', [$token['family']]);
        out([]);
    }
    if ($what === 'user' && $method === 'PUT') {
        $password = (string) ($body['password'] ?? '');
        if (strlen($password) < 8) {
            fail('The password needs 8 characters or more.');
        }
        run('UPDATE users SET password_hash = ? WHERE id = ?', [password_hash($password, PASSWORD_DEFAULT), $id]);
        // Every other sign-in ends.
        run('DELETE FROM tokens WHERE user_id = ? AND family <> ?', [$id, $token['family']]);
        out(['id' => $id, 'email' => $user['email']]);
    }
    if ($what === 'factors' && $method === 'GET') {
        out(['on' => (bool) $user['totp_on']]);
    }
    if ($what === 'factors' && $method === 'POST') {
        if ($user['totp_on']) {
            fail('Two-step sign-in is already on.');
        }
        $secret = '';
        for ($i = 0; $i < 32; $i++) {
            $secret .= B32[random_int(0, 31)];
        }
        run('UPDATE users SET totp_secret = ? WHERE id = ?', [$secret, $id]);
        out(['secret' => $secret, 'uri' => 'otpauth://totp/OpenView:' . rawurlencode($user['email']) . "?secret=$secret&issuer=OpenView"]);
    }
    if ($what === 'factors/verify' && $method === 'POST') {
        slow_down($user['email']);
        if (!$user['totp_secret'] || $user['totp_on'] || !second_step($user, (string) ($body['code'] ?? ''))) {
            missed($user['email']);
            fail('That code is wrong.');
        }
        $codes = array_map(function () {
            return random(5);
        }, range(1, 8));
        run('UPDATE users SET totp_on = 1, backup_codes = ? WHERE id = ?', [json_encode(array_map(function ($c) {
            return hash('sha256', $c);
        }, $codes)), $id]);
        out(['backup_codes' => $codes]);
    }
    if ($what === 'factors/remove' && $method === 'POST') {
        slow_down($user['email']);
        if (!$user['totp_on'] || !second_step($user, (string) ($body['code'] ?? ''))) {
            missed($user['email']);
            fail('That code is wrong.');
        }
        run('UPDATE users SET totp_on = 0, totp_secret = NULL, backup_codes = NULL WHERE id = ?', [$id]);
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
