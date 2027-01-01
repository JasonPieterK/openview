-- Import in cPanel > phpMyAdmin into the new, empty OpenView database.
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
