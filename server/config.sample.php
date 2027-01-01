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
    // OAuth "Web application" client. Redirect URI: <url>/auth/v1/callback/google
    'google_id' => '',
    'google_secret' => '',
    // Android and desktop client IDs whose ID tokens are also accepted.
    'google_also' => [],
    // GitHub OAuth app. Callback URL: <url>/auth/v1/callback/github
    'github_id' => '',
    'github_secret' => '',
];
