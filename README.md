# Simple Yatzy webapp
Dependencies:
```
docker
docker compose
```

## Quick start
To get yatzy up and running, make sure docker is running, and 
there is a .env file that contains the following

```
DATABASE_NAME="<name>"
DATABASE_USER="<user>"
DATABASE_PASSWORD="<password>"

ALLOW_NEW_USERS=<bool>

# Optional
COOKIE_SECURE=<bool>
```

Optional COOKIE_SECURE variable can be set to true or false
to override the automatic detection whether cookies should only
be sent over https or not.

All that is needed after that is to run

```
make restart
```

Alternatively 

```
make
docker compose up --build
```

can be used.

## Tests

Run all server and web tests with:

```
make test
```

The server tests can also be run on their own with:

```
cd server
./test.sh
```

`test.sh` starts a throwaway postgres container for the run, so the tests never
touch the database of a running game. Every test creates its own schema, which
means the tests can run in parallel. To use an existing database instead, set
`TEST_DATABASE_URL` (for example
`postgres://user:password@localhost:5432/postgres`) and run `cargo test`.

The web tests use Vitest and React Testing Library. Run them with:

```
cd web
npm test
```

## Accounts

Players log in with an account that they create from the website.
Each account can be restricted from playing or allowed to play
using the 2 scripts in the project root directory:

```bash
./allow-user username
./disallow-user username
```

if `ALLOW_NEW_USERS` is set to false new users have to be
enabled manually with `./allow-user username` or directly:

```bash
docker compose exec db psql -U <user> -d <name> \
	-c "UPDATE users SET allowed=true WHERE username='<username>';"
```

Login sessions are stored in the database as hashed tokens and are
valid for 30 days. Logging out removes the session from the database.

Since the database schema was redesigned for accounts, databases
created with an older version of the schema do not work anymore and
need to be recreated, which wipes all existing scores:

```
docker compose down -v
make restart
```
