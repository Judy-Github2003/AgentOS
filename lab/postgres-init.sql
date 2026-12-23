-- Executed by the official PostgreSQL entrypoint only on a fresh lab volume.
-- The Odoo role may create its lab database via the UI, without superuser rights.
\set ON_ERROR_STOP on
\set odoo_password `cat /run/secrets/odoo_db`
CREATE ROLE odoo LOGIN CREATEDB NOSUPERUSER NOCREATEROLE PASSWORD :'odoo_password';
\unset odoo_password
