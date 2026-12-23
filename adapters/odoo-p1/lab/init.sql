\set pwd `cat /run/secrets/odoo_db`
SELECT format('CREATE ROLE odoo LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE PASSWORD %L', :'pwd')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'odoo') \gexec
SELECT 'CREATE DATABASE agentos_p1 OWNER odoo'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'agentos_p1') \gexec
