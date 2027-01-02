-- Import in cPanel > phpMyAdmin into the OpenView database.
-- On a database that is already in use this only adds the missing tables: it changes and
-- deletes nothing. The server also adds them by itself at its first request (api/lib.php).
CREATE TABLE IF NOT EXISTS users (
  id VARCHAR(32) PRIMARY KEY,
  email VARCHAR(190) NOT NULL UNIQUE,
  password_hash VARCHAR(255),
  confirmed INT NOT NULL DEFAULT 0,
  totp_secret VARCHAR(64),
  totp_on INT NOT NULL DEFAULT 0,
  totp_used BIGINT NOT NULL DEFAULT 0,
  backup_codes TEXT
);
CREATE TABLE IF NOT EXISTS tokens (
  hash VARCHAR(64) PRIMARY KEY,
  user_id VARCHAR(32),
  kind VARCHAR(10) NOT NULL,
  family VARCHAR(32),
  data TEXT,
  expires BIGINT NOT NULL
);
CREATE TABLE IF NOT EXISTS attempts (
  who VARCHAR(64) NOT NULL,
  at BIGINT NOT NULL
);
CREATE TABLE IF NOT EXISTS settings (
  user_id VARCHAR(32) PRIMARY KEY,
  data MEDIUMTEXT,
  updated_at VARCHAR(40)
);
CREATE TABLE IF NOT EXISTS relay (
  user_id VARCHAR(32) PRIMARY KEY,
  want TEXT,
  want_at VARCHAR(40),
  live MEDIUMTEXT,
  live_at VARCHAR(40),
  hist MEDIUMTEXT,
  hist_at VARCHAR(40)
);
-- Added with the 18+ accounts. Keep in step with NEW_TABLES in api/lib.php.
CREATE TABLE IF NOT EXISTS security (
  user_id VARCHAR(32) PRIMARY KEY,
  adult_at BIGINT NOT NULL DEFAULT 0,
  terms_at BIGINT NOT NULL DEFAULT 0,
  mail_step INT NOT NULL DEFAULT 0,
  delete_at BIGINT NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS sessions (
  family VARCHAR(32) PRIMARY KEY,
  user_id VARCHAR(32) NOT NULL,
  created BIGINT NOT NULL,
  seen BIGINT NOT NULL
);
CREATE TABLE IF NOT EXISTS signins (
  user_id VARCHAR(32) NOT NULL,
  at BIGINT NOT NULL,
  id VARCHAR(16) NOT NULL,
  how VARCHAR(20) NOT NULL,
  device VARCHAR(64) NOT NULL,
  label VARCHAR(40) NOT NULL,
  near VARCHAR(64) NOT NULL,
  place VARCHAR(45) NOT NULL,
  PRIMARY KEY (user_id, at, id)
);
CREATE TABLE IF NOT EXISTS tries (
  who VARCHAR(64) NOT NULL,
  at BIGINT NOT NULL,
  id VARCHAR(16) NOT NULL,
  PRIMARY KEY (who, at, id)
);
CREATE TABLE IF NOT EXISTS schema_info (
  version INT PRIMARY KEY
);
