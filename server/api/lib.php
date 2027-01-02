<?php
// The parts behind index.php: storage, limits, mails, passwords and two-step codes.
// Only definitions: opening this file by itself does nothing. Kept to PHP 7.2.
declare(strict_types=1);

const DAY = 86400;
const IDLE = 30 * DAY;
const LONGEST = 180 * DAY;
const DELETE_WAIT = 30 * DAY;
const UNDO_WAIT = 7 * DAY;
/** How long after signing in a new password needs no further proof (a reset link signs in first). */
const FRESH = 900;

/** Tables added since the first release; the same as in schema.sql. Nothing older is changed. */
const NEW_TABLES = [
    'CREATE TABLE IF NOT EXISTS security (user_id VARCHAR(32) PRIMARY KEY, adult_at BIGINT NOT NULL DEFAULT 0, terms_at BIGINT NOT NULL DEFAULT 0, mail_step INT NOT NULL DEFAULT 0, delete_at BIGINT NOT NULL DEFAULT 0)',
    'CREATE TABLE IF NOT EXISTS sessions (family VARCHAR(32) PRIMARY KEY, user_id VARCHAR(32) NOT NULL, created BIGINT NOT NULL, seen BIGINT NOT NULL)',
    'CREATE TABLE IF NOT EXISTS signins (user_id VARCHAR(32) NOT NULL, at BIGINT NOT NULL, id VARCHAR(16) NOT NULL, how VARCHAR(20) NOT NULL, device VARCHAR(64) NOT NULL, label VARCHAR(40) NOT NULL, near VARCHAR(64) NOT NULL, place VARCHAR(45) NOT NULL, PRIMARY KEY (user_id, at, id))',
    'CREATE TABLE IF NOT EXISTS tries (who VARCHAR(64) NOT NULL, at BIGINT NOT NULL, id VARCHAR(16) NOT NULL, PRIMARY KEY (who, at, id))',
    'CREATE TABLE IF NOT EXISTS schema_info (version INT PRIMARY KEY)',
];

function out($body, int $status = 200): void {
    http_response_code($status);
    header('Content-Type: application/json');
    header('Cache-Control: no-store');
    echo json_encode($body);
    exit;
}
function fail(string $msg, int $status = 400, string $code = '', array $more = []): void {
    if (!empty($GLOBALS['in_browser'])) {
        page('<p role="alert">' . html($msg) . '</p><p>You can close this page and go back to OpenView.</p>', $status);
    }
    out(['msg' => $msg, 'error_code' => $code] + $more, $status);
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

/** Brings a database of an earlier release up to date, once. Safe to run twice or at the same time. */
function upgrade(): void {
    global $db;
    try {
        if (one('SELECT version FROM schema_info')) {
            return;
        }
    } catch (PDOException $e) {
        // Not there yet: made below.
    }
    foreach (NEW_TABLES as $sql) {
        $db->exec($sql);
    }
    if (server_key(false) !== null) {
        // A 32-letter secret is one that was stored before they were encrypted.
        foreach (run('SELECT id, totp_secret FROM users WHERE totp_secret IS NOT NULL')->fetchAll() as $u) {
            if (strlen($u['totp_secret']) === 32) {
                run('UPDATE users SET totp_secret = ? WHERE id = ? AND totp_secret = ?', [seal(unb32($u['totp_secret']), $u['id']), $u['id'], $u['totp_secret']]);
            }
        }
    }
    try {
        run('INSERT INTO schema_info (version) VALUES (2)');
    } catch (PDOException $e) {
        // Another request was first.
    }
}

/** The secret of this server: from the settings file, or made once and kept beside it. */
function server_key(bool $must = true): ?string {
    global $config, $config_path;
    static $key = null;
    if ($key !== null) {
        return $key;
    }
    $set = (string) ($config['secret'] ?? '');
    if (strlen($set) >= 32 && strpos($set, 'REPLACE_ME') !== 0) {
        return $key = hash('sha256', $set, true);
    }
    $f = @fopen(dirname($config_path) . '/openview-key.php', 'c+');
    if ($f && flock($f, LOCK_EX)) {
        $text = (string) stream_get_contents($f);
        if (!preg_match('/[0-9a-f]{64}/', $text, $m)) {
            @chmod(dirname($config_path) . '/openview-key.php', 0600);
            $m = [random()];
            $text = "<?php // Back this up with openview-config.php. Never change it.\nreturn '{$m[0]}';\n";
            if (fwrite($f, $text) !== strlen($text) || !fflush($f)) {
                $m = [];
            }
        }
        fclose($f);
        if ($m) {
            return $key = hash('sha256', $m[0], true);
        }
    }
    if ($must) {
        error_log("OpenView: set 'secret' in openview-config.php, or let PHP write in its folder");
        fail('The account server is not set up. Try again later.', 500);
    }
    return null;
}
/** A short code cannot be guessed from its stored form without the server's secret. */
function short_hash(string $for, string $code): string {
    return hash_hmac('sha256', $for . '|' . $code, server_key());
}
/** 20 bytes in, 64 letters out, which is what the old column holds. */
function seal(string $raw, string $user): string {
    $iv = random_bytes(12);
    $box = openssl_encrypt($raw, 'aes-256-gcm', server_key(), OPENSSL_RAW_DATA, $iv, $tag, $user);
    return base64_encode($iv . $tag . $box);
}
function unseal(string $stored, string $user): string {
    if (strlen($stored) === 32) {
        return unb32($stored);
    }
    $all = (string) base64_decode($stored);
    $raw = openssl_decrypt(substr($all, 28), 'aes-256-gcm', server_key(), OPENSSL_RAW_DATA, substr($all, 0, 12), substr($all, 12, 16), $user);
    if ($raw === false) {
        error_log('OpenView: an authenticator secret cannot be read. Was the server secret changed?');
        fail('The account server is not set up. Try again later.', 500);
    }
    return $raw;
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
function user_by(string $column, ?string $value): ?array {
    return one($column === 'id' ? 'SELECT * FROM users WHERE id = ?' : 'SELECT * FROM users WHERE email = ?', [$value]);
}
/** The newer facts of an account; one from an earlier release has none yet. */
function security(string $user): array {
    return one('SELECT * FROM security WHERE user_id = ?', [$user])
        ?? ['user_id' => $user, 'adult_at' => 0, 'terms_at' => 0, 'mail_step' => 0, 'delete_at' => 0];
}
function set_security(string $user, string $column, int $value): void {
    if (!in_array($column, ['adult_at', 'terms_at', 'mail_step', 'delete_at'], true)) {
        throw new InvalidArgumentException($column);
    }
    if (!one('SELECT user_id FROM security WHERE user_id = ?', [$user])) {
        try {
            run('INSERT INTO security (user_id) VALUES (?)', [$user]);
        } catch (PDOException $e) {
            // Another request was first.
        }
    }
    run("UPDATE security SET $column = ? WHERE user_id = ?", [$value, $user]);
}

// Who is asking.

/** The address; for IPv6 the part that one home or phone keeps. */
function address(): string {
    $raw = @inet_pton($_SERVER['REMOTE_ADDR'] ?? '') ?: '';
    return strlen($raw) === 16 ? inet_ntop(substr($raw, 0, 8) . str_repeat("\0", 8)) . '/64' : (string) ($_SERVER['REMOTE_ADDR'] ?? '');
}
/** The network without the last part, as it is shown to the owner of the account. */
function place(): string {
    $raw = @inet_pton($_SERVER['REMOTE_ADDR'] ?? '') ?: '';
    return strlen($raw) === 4 ? inet_ntop(substr($raw, 0, 3) . "\0") . '/24' : (strlen($raw) === 16 ? inet_ntop(substr($raw, 0, 6) . str_repeat("\0", 10)) . '/48' : '');
}
function near(): string {
    return hash_hmac('sha256', place(), server_key());
}
function device(): string {
    $id = (string) ($_SERVER['HTTP_X_OPENVIEW_DEVICE'] ?? '');
    return preg_match('/^[0-9a-f]{32}$/', $id) ? hash('sha256', $id) : '';
}
function device_label(): string {
    $name = (string) ($_SERVER['HTTP_X_OPENVIEW_SYSTEM'] ?? '');
    return in_array($name, ['Windows', 'Android', 'Linux', 'macOS'], true) ? $name : 'An earlier OpenView';
}
/** Whether this network has signed in to the account before. Strangers' tries never count against it. */
function familiar(?string $user): bool {
    return $user !== null && one('SELECT at FROM signins WHERE user_id = ? AND near = ?', [$user, near()]) !== null;
}

// Limits. A try is counted before it is judged, so that many at once cannot slip through,
// and taken back when it was right.

function counted(string $who, int $seconds): int {
    return (int) one('SELECT COUNT(*) AS n FROM tries WHERE who = ? AND at > ?', [hash('sha256', $who), time() - $seconds])['n'];
}
function count_try(string $who): array {
    $row = [hash('sha256', $who), time(), random(8)];
    run('INSERT INTO tries (who, at, id) VALUES (?, ?, ?)', $row);
    return $row;
}
/** `$limits` is a list of [how many, in how many seconds]. */
function spend(string $who, array $limits, string $msg = 'Too many tries. Wait a while, then try again.'): array {
    $row = count_try($who);
    foreach ($limits as [$most, $seconds]) {
        if (counted($who, $seconds) > $most) {
            refund([$row]);
            fail($msg, 429, 'too_many');
        }
    }
    return $row;
}
function refund(array $rows): void {
    foreach ($rows as $row) {
        run('DELETE FROM tries WHERE who = ? AND at = ? AND id = ?', $row);
    }
}
/** Mails to one address: 5 an hour from one network, 20 from all strangers together. */
function spend_mail(string $email, ?string $user): void {
    $msg = 'Too many mails asked for. Wait an hour, or use the newest one.';
    spend('mail|' . address(), [[30, 3600]], $msg);
    spend('mail|' . $email . '|' . address(), [[5, 3600]], $msg);
    if (!familiar($user)) {
        spend('mail|' . $email, [[20, 3600]], $msg);
    }
}

// Mails go out after the answer where the host can do that, so that the time taken does not
// tell whether an address has an account.

$later = [];
function post_mail(string $to, string $subject, string $text): void {
    global $later;
    $later[] = [$to, $subject, $text];
}
function send_later(): void {
    global $later, $config;
    if ($later && function_exists('fastcgi_finish_request')) {
        fastcgi_finish_request();
    } elseif ($later && function_exists('litespeed_finish_request')) {
        litespeed_finish_request();
    }
    foreach ($later as [$to, $subject, $text]) {
        if (!empty($config['mail_log'])) {
            file_put_contents($config['mail_log'], "To: $to\nSubject: $subject\n\n$text\n\n", FILE_APPEND);
        } elseif (!mail($to, $subject, $text, "From: OpenView <{$config['mail_from']}>\r\nContent-Type: text/plain; charset=utf-8")) {
            error_log('OpenView: a mail was not accepted for sending');
        }
    }
    $later = [];
}
function send_link(string $email, string $subject, string $text, string $token, string $page = 'verify'): void {
    global $config;
    post_mail($email, $subject, $text . "\n\n" . $config['url'] . "/auth/v1/$page?token=" . $token . "\n\nDid not ask for this? Ignore this mail.\n");
}
/** Tells the owner of a change to the account. */
function notice(string $email, string $what): void {
    post_mail($email, 'Your OpenView account: ' . $what, "$what.\nWhen: " . gmdate('j F Y, H:i') . " UTC. Network: " . place() . "\n\n"
        . "Was this not you? In OpenView press Forgot password and choose a new one. That signs out every other device.\n");
}

// Passwords.

/** bcrypt reads 72 bytes only, so a longer password goes in as a hash of all of it. */
function password_input(string $password): string {
    return strlen($password) > 72 ? base64_encode(hash('sha384', $password, true)) : $password;
}
function hash_password(string $password): string {
    return password_hash(password_input($password), PASSWORD_DEFAULT);
}
/** Takes as long for an account that does not exist. */
function right_password(?array $user, string $password): bool {
    $hash = $user['password_hash'] ?? null;
    if (strlen($password) > 1024 || strpos($password, "\0") !== false) {
        return false;
    }
    $ok = password_verify(password_input($password), $hash ?? '$2y$10$VimCjWYZkhl/coM3dLpLrOCFCe9BBlf8XyWMBmiTGe4p1pB7ZWkl.');
    // Long ones from before, when only the first 72 bytes were kept.
    return $hash !== null && ($ok || strlen($password) > 72 && password_verify($password, $hash));
}
function common_password(string $password, string $email): bool {
    $words = require __DIR__ . '/words.php';
    $low = strtolower($password);
    $name = preg_replace('/[^a-z]/', '', strtolower((string) strstr($email, '@', true)));
    // The same few characters, a run such as 1234567890, or a short piece typed again and again.
    if (strlen(count_chars($low, 3)) < 5 || strpos('01234567890123456789 9876543210987654321 abcdefghijklmnopqrstuvwxyz zyxwvutsrqponmlkjihgfedcba', $low) !== false
        || preg_match('/^(.{1,6})\1+$/s', $low)) {
        return true;
    }
    // Digits alone may be long and random; only the runs above are refused.
    if (ctype_digit($low)) {
        return strlen($low) < 16;
    }
    // A known word with a few digits or signs around it, also with 0 for o and the like.
    $core = preg_replace('/^[^a-z]+|[^a-z]+$/', '', $low);
    foreach ([$core, strtr($core, '0134578@$!', 'oieastbasi')] as $w) {
        $w = preg_replace('/[^a-z]/', '', $w);
        if (strlen($low) - strlen($w) <= 8 && (isset($words[$w]) || strlen($name) > 3 && $w === $name)) {
            return true;
        }
    }
    return false;
}
/** Stops with the reason when a new password will not do. */
function check_new_password(string $password, string $email): void {
    $long = preg_match_all('/./us', $password);
    if ($long === false || strpos($password, "\0") !== false) {
        fail('The password has a character that cannot be used.', 400, 'weak_password');
    }
    if ($long < 10) {
        fail('The password needs 10 characters or more.', 400, 'weak_password');
    }
    if (strlen($password) > 1024) {
        fail('The password is too long.', 400, 'weak_password');
    }
    if (common_password($password, $email)) {
        fail('That password is easy to guess. Choose another, such as four words in a row.', 400, 'weak_password');
    }
}

// Age: asked once, judged, and never stored.

/** Why a birth date will not do, or null. */
function age_problem(string $birth, string $email): ?string {
    $no = 'You must be 18 or older to have an OpenView account. The app works without one.';
    $who = 'age|' . $email . '|' . address();
    if (counted($who, DAY) > 0) {
        return $no;
    }
    if (!preg_match('/^(\d{4})-(\d{2})-(\d{2})$/', $birth, $m) || !checkdate((int) $m[2], (int) $m[3], (int) $m[1])) {
        return 'Type your birth date as year-month-day, such as 1990-12-31.';
    }
    $age = (int) gmdate('Y') - (int) $m[1] - (gmdate('m-d') < "{$m[2]}-{$m[3]}" ? 1 : 0);
    if ($age < 0 || $age > 120) {
        return 'Check the birth date.';
    }
    if ($age < 18) {
        // Another date cannot be tried straight away. Only a hash of the address is kept, for a day.
        count_try($who);
        return $no;
    }
    return null;
}

/** The account for an address its owner has just proved, made or confirmed. */
function new_user(string $email, ?string $hash): array {
    $user = user_by('email', $email);
    if (!$user) {
        run('INSERT INTO users (id, email, password_hash, confirmed) VALUES (?, ?, ?, 1)', [random(16), $email, $hash]);
    } elseif (!$user['confirmed']) {
        // Somebody signed up with this address and never proved it: their password goes.
        run('UPDATE users SET confirmed = 1, password_hash = ? WHERE id = ?', [$hash, $user['id']]);
    }
    $user = user_by('email', $email);
    set_security($user['id'], 'adult_at', time());
    set_security($user['id'], 'terms_at', time());
    return $user;
}

// Sessions.

/** A pair of tokens for one signed-in device: 30 days unused, 180 days at most. */
function tokens_out(array $user, string $family, int $created, array $more = []): void {
    $left = $created + LONGEST - time();
    out([
        'access_token' => make_token('access', $user['id'], min(3600, $left), [], $family),
        'refresh_token' => make_token('refresh', $user['id'], min(IDLE, $left), [], $family),
        'user' => ['id' => $user['id'], 'email' => $user['email']],
    ] + $more);
}
function session(array $user, string $how): void {
    $family = random(16);
    $now = time();
    run('DELETE FROM tokens WHERE expires <= ?', [$now]);
    run('INSERT INTO sessions (family, user_id, created, seen) VALUES (?, ?, ?, ?)', [$family, $user['id'], $now, $now]);
    $more = [];
    if (security($user['id'])['delete_at'] > 0) {
        set_security($user['id'], 'delete_at', 0);
        $more['kept'] = true;
        notice($user['email'], 'You signed in, so the account will not be deleted');
    }
    $any = one('SELECT at FROM signins WHERE user_id = ?', [$user['id']]);
    $known = familiar($user['id']) || device() !== '' && one('SELECT at FROM signins WHERE user_id = ? AND device = ?', [$user['id'], device()]);
    if ($any && !$known) {
        notice($user['email'], 'New sign-in from ' . device_label());
    }
    run('INSERT INTO signins (user_id, at, id, how, device, label, near, place) VALUES (?, ?, ?, ?, ?, ?, ?, ?)',
        [$user['id'], $now, random(8), $how, device(), device_label(), near(), place()]);
    tokens_out($user, $family, $now, $more);
}
/** Ends every session and pending link of an account but one. An undo link stays good. */
function end_sessions(string $user, string $except = ''): void {
    run("DELETE FROM tokens WHERE user_id = ? AND kind <> 'undo' AND (family IS NULL OR family = '' OR family <> ?)", [$user, $except]);
    run('DELETE FROM sessions WHERE user_id = ? AND family <> ?', [$user, $except]);
}
/** Accounts whose 30 days are over, and old traces. Called with every account request; there is no cron. */
function tidy(): void {
    $now = time();
    foreach (run('SELECT user_id FROM security WHERE delete_at > 0 AND delete_at <= ?', [$now])->fetchAll() as $row) {
        foreach (['settings', 'relay', 'tokens', 'sessions', 'signins'] as $table) {
            run("DELETE FROM $table WHERE user_id = ?", [$row['user_id']]);
        }
        run('DELETE FROM users WHERE id = ?', [$row['user_id']]);
        run('DELETE FROM security WHERE user_id = ?', [$row['user_id']]);
    }
    if (random_int(0, 49) === 0) {
        run('DELETE FROM tries WHERE at < ?', [$now - 8 * DAY]);
        run('DELETE FROM signins WHERE at < ?', [$now - LONGEST]);
        run('DELETE FROM sessions WHERE created < ? OR seen < ?', [$now - LONGEST, $now - 2 * IDLE - DAY]);
    }
}

// Two-step codes (RFC 6238), as authenticator apps make them.
const B32 = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
function b32(string $raw): string {
    $bits = '';
    foreach (str_split($raw) as $c) {
        $bits .= str_pad(decbin(ord($c)), 8, '0', STR_PAD_LEFT);
    }
    $text = '';
    foreach (str_split($bits, 5) as $b) {
        $text .= B32[bindec(str_pad($b, 5, '0'))];
    }
    return $text;
}
function unb32(string $secret): string {
    $bits = '';
    foreach (str_split($secret) as $c) {
        $bits .= str_pad(decbin((int) strpos(B32, $c)), 5, '0', STR_PAD_LEFT);
    }
    $raw = '';
    foreach (str_split($bits, 8) as $b) {
        if (strlen($b) === 8) {
            $raw .= chr(bindec($b));
        }
    }
    return $raw;
}
function totp(string $key, int $step): string {
    $mac = hash_hmac('sha1', pack('J', $step), $key, true);
    $at = ord($mac[19]) & 15;
    $num = unpack('N', substr($mac, $at, 4))[1] & 0x7fffffff;
    return str_pad((string) ($num % 1000000), 6, '0', STR_PAD_LEFT);
}
/** The code of the moment from an authenticator, each usable once. */
function right_totp(array $user, string $code): bool {
    $key = unseal((string) $user['totp_secret'], $user['id']);
    $now = intdiv(time(), 30);
    foreach ([$now - 1, $now, $now + 1] as $s) {
        if (hash_equals(totp($key, $s), $code)) {
            return run('UPDATE users SET totp_used = ? WHERE id = ? AND totp_used < ?', [$s, $user['id'], $s])->rowCount() === 1;
        }
    }
    return false;
}
function right_backup(array $user, string $code): bool {
    $left = json_decode($user['backup_codes'] ?? '[]', true) ?: [];
    // The second form is how they were stored before.
    foreach ([short_hash('backup|' . $user['id'], $code), hash('sha256', $code)] as $hash) {
        $at = array_search($hash, $left, true);
        if ($at !== false) {
            unset($left[$at]);
            return run('UPDATE users SET backup_codes = ? WHERE id = ? AND backup_codes = ?', [json_encode(array_values($left)), $user['id'], $user['backup_codes']])->rowCount() === 1;
        }
    }
    return false;
}
/** Ten codes, shown once. */
function new_backup(string $user): array {
    $codes = array_map(function () {
        return random(5);
    }, range(1, 10));
    run('UPDATE users SET backup_codes = ? WHERE id = ?', [json_encode(array_map(function ($c) use ($user) {
        return short_hash('backup|' . $user, $c);
    }, $codes)), $user]);
    return $codes;
}
/** An 8-digit code by mail: 'mfa' at sign-in, 'proof' before a change to the account. */
function mail_code(array $user, string $kind, string $family = ''): void {
    spend_mail($user['email'], $user['id']);
    $code = str_pad((string) random_int(0, 99999999), 8, '0', STR_PAD_LEFT);
    make_token($kind, $user['id'], 900, ['code' => short_hash("$kind|{$user['id']}|$family", $code)], $family);
    $why = $kind === 'mfa' ? 'finish signing in to' : 'confirm a change to';
    post_mail($user['email'], 'Your OpenView code', "Type this code in OpenView to $why your account:\n\n$code\n\nIt works once, for 15 minutes. Never give it to anyone.\n"
        . ($kind === 'mfa' ? "Did not ask for this? Somebody knows your password: change it.\n" : "Did not ask for this? Sign out everywhere, in Settings, Security.\n"));
}
/** `$use` takes the code, so that it works once; without it this only looks. */
function right_mailed(array $user, string $kind, string $code, string $family = '', bool $use = true): bool {
    $hash = short_hash("$kind|{$user['id']}|$family", $code);
    foreach (run('SELECT hash, data FROM tokens WHERE user_id = ? AND kind = ? AND family = ? AND expires > ?', [$user['id'], $kind, $family, time()])->fetchAll() as $row) {
        if (hash_equals((string) json_decode($row['data'], true)['code'], $hash)) {
            if (!$use) {
                return true;
            }
            $mine = run('DELETE FROM tokens WHERE hash = ?', [$row['hash']])->rowCount() === 1;
            run('DELETE FROM tokens WHERE user_id = ? AND kind = ? AND family = ?', [$user['id'], $kind, $family]);
            return $mine;
        }
    }
    return false;
}
/** Which second step an account wants: 'app', 'mail' or none. */
function step_of(array $user): string {
    return $user['totp_on'] ? 'app' : (security($user['id'])['mail_step'] ? 'mail' : '');
}
/** 8 wrong codes a minute, 20 a day, 60 a week. Only somebody past the first step gets here. */
function second_step(array $user, string $code): bool {
    $code = strtolower((string) preg_replace('/[\s-]+/', '', $code));
    $try = spend('step|' . $user['id'], [[8, 60], [20, DAY], [60, 7 * DAY]], 'Too many wrong codes. Wait, then try again.');
    $ok = $user['totp_on'] ? right_totp($user, $code) : right_mailed($user, 'mfa', $code);
    if ($ok || right_backup($user, $code)) {
        refund([$try]);
        return true;
    }
    return false;
}
function need_second_step(array $user, array $body): void {
    $step = step_of($user);
    if ($step === '') {
        return;
    }
    $code = (string) ($body['totp'] ?? '');
    if ($code === '') {
        if ($step === 'mail') {
            mail_code($user, 'mfa');
        }
        fail($step === 'mail' ? 'Type the 8-digit code we mailed you.' : 'Type the 6-digit code from your authenticator app.', 401, 'mfa_required', ['way' => $step]);
    }
    if (!second_step($user, $code)) {
        fail('That code is wrong.', 401, 'mfa_required', ['way' => $step]);
    }
}
/** The mailed code, and the authenticator's where there is one, before a change that matters. */
function need_proof(array $user, string $family, array $body, bool $app = true): void {
    $code = (string) preg_replace('/\D+/', '', (string) ($body['proof'] ?? ''));
    if ($code === '') {
        fail('Type the code we mail you first. If OpenView does not ask for one, update it.', 403, 'proof_required');
    }
    $try = spend('proof|' . $user['id'], [[8, 60], [20, DAY], [60, 7 * DAY]], 'Too many wrong codes. Wait, then try again.');
    $old = 'The code from the mail is wrong or too old.';
    if (!right_mailed($user, 'proof', $code, $family, false)) {
        fail($old, 403, 'proof_required');
    }
    if ($app && $user['totp_on'] && !second_step($user, (string) ($body['code'] ?? ''))) {
        fail('The code from your authenticator app is wrong.', 403, 'code_required');
    }
    if (!right_mailed($user, 'proof', $code, $family)) {
        fail($old, 403, 'proof_required');
    }
    refund([$try]);
}

// Pages shown in the browser.

function page(string $inside, int $status = 200): void {
    http_response_code($status);
    header('Content-Type: text/html; charset=utf-8');
    header('Cache-Control: no-store');
    header('Referrer-Policy: no-referrer');
    header('X-Frame-Options: DENY');
    header("Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; frame-ancestors 'none'");
    echo '<!doctype html><html lang="en"><meta name="viewport" content="width=device-width,initial-scale=1"><title>OpenView</title>'
        . '<style>body{font:16px/1.5 system-ui;background:#111418;color:#e3e7ec;display:grid;place-items:center;min-height:90vh;margin:0;padding:16px}'
        . 'main{width:280px}a{color:#8fb2f7}input,button{font:inherit;border:1px solid #6b7686;border-radius:10px;padding:12px;margin:4px 0 12px;width:100%;box-sizing:border-box;display:block}'
        . 'input[type=checkbox]{display:inline;width:auto;margin:0 8px 0 0}button{background:#5b8def;border:0;color:#0b1220}[role=alert]{color:#ff9a9a}</style>'
        . '<main>' . $inside . '</main></html>';
    exit;
}
function html(string $text): string {
    return htmlspecialchars($text, ENT_QUOTES, 'UTF-8');
}
function form(string $action, string $token, string $fields, string $button, string $wrong = ''): string {
    global $config;
    return ($wrong === '' ? '' : '<p role="alert">' . html($wrong) . '</p>')
        . '<form method="post" action="' . html($config['url'] . '/auth/v1/' . $action) . '"><input type="hidden" name="token" value="' . html($token) . '">' . $fields . '<button>' . html($button) . '</button></form>';
}
/** Asks for the two-step code before the browser goes back to the app. */
function ask_code(array $user, array $data, string $wrong = ''): void {
    $mail = step_of($user) === 'mail';
    page(form('step', make_token('ticket', $user['id'], 900, $data),
        '<label>' . ($mail ? 'Type the 8-digit code we mailed you, or a backup code.' : 'Type the code from your authenticator app, or a backup code.')
        . '<input name="totp" autocomplete="one-time-code" required autofocus></label>', 'Continue', $wrong));
}
/** A new account through Google or GitHub: age and terms first. */
function ask_age(array $data, string $wrong = ''): void {
    global $config;
    $url = (string) ($config['terms_url'] ?? '');
    $terms = strpos($url, 'https://') === 0 ? '<a href="' . html($url) . '" target="_blank" rel="noopener noreferrer">terms of use</a>' : 'terms of use (in OpenView: Settings, Legal)';
    page('<h1>Create your account</h1><p>' . html($data['email']) . '</p>' . form('adult', make_token('adult', null, 900, $data),
        '<label>Birth date<input type="date" name="birth" required></label><p>We check that you are 18 or older and do not store the date.</p>'
        . '<p><label><input type="checkbox" name="terms" value="1" required>I accept the ' . $terms . '</label></p>', 'Create account', $wrong));
}
/** The app listens on this computer only, so nothing else may receive a sign-in code. */
function loopback(string $url): string {
    if ($url !== 'http://127.0.0.1:53682/callback') {
        fail('Unknown return address.');
    }
    return $url;
}
function back(array $user, array $data): void {
    $code = make_token('code', $user['id'], 300, ['challenge' => $data['challenge'], 'how' => $data['how'] ?? 'link']);
    header('Cache-Control: no-store');
    header('Location: ' . $data['redirect'] . '?code=' . $code);
    exit;
}
/** `$mailed`: the person came from a link in their mail, so a mailed code would prove nothing more. */
function finish(array $user, array $data, bool $mailed): void {
    $step = step_of($user);
    if ($step === 'app' || $step === 'mail' && !$mailed) {
        if ($step === 'mail') {
            mail_code($user, 'mfa');
        }
        ask_code($user, $data);
    }
    back($user, $data);
}

// Google and GitHub.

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
/** An address as it is stored. Others are refused: the database may take é for e. */
function clean_email(string $email): string {
    $email = strtolower(trim($email));
    if (!filter_var($email, FILTER_VALIDATE_EMAIL) || strlen($email) > 190) {
        fail('That is not an email address.');
    }
    return $email;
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
    return clean_email((string) $t['email']);
}
