<?php
// Copy to openview-config.php OUTSIDE the public folder (one level above it) and fill in.
return [
    // MySQL database made in cPanel > MySQL Databases.
    'dsn' => 'mysql:host=localhost;dbname=REPLACE_ME_DB_NAME;charset=utf8mb4',
    'db_user' => 'REPLACE_ME_DB_USER',
    'db_password' => 'REPLACE_ME_DB_PASSWORD',
    // Where this folder is reached from outside, without a slash at the end.
    'url' => 'https://REPLACE_ME_HOST/openview-api',
    // Sender of the confirmation and password mails: a mailbox made in cPanel.
    'mail_from' => 'support@360framed.com',
    // Signs short codes and encrypts authenticator secrets. Left as it is, the server makes its own
    // and keeps it in openview-key.php beside this file. Back up whichever you use and never change
    // it: without it, authenticator and backup codes stop working.
    'secret' => 'REPLACE_ME_SERVER_SECRET',
    // The terms linked where a new account is made in the browser.
    'terms_url' => 'REPLACE_ME_TERMS_URL',
    // OAuth "Web application" client. Redirect URI: <url>/auth/v1/callback/google
    'google_id' => '',
    'google_secret' => '',
    // Android and desktop client IDs whose ID tokens are also accepted.
    'google_also' => [],
    // GitHub OAuth app. Callback URL: <url>/auth/v1/callback/github
    'github_id' => '',
    'github_secret' => '',
];
