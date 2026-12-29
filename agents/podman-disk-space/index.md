# Podman disk space

All projects share one Podman VM. When its disk fills, every container build fails.

## Leave nothing behind

- Run throwaway containers with `podman run --rm`.
- Remove containers you started with `podman rm -f -v NAME`. Without `-v`,
  the anonymous volume stays behind.
- Give test databases `--tmpfs /var/lib/postgresql` (PostgreSQL 18 and later),
  so nothing is written to disk.
- In scripts, clean up on failure too:
  `trap 'podman rm -f -v "$name" >/dev/null 2>&1 || true' EXIT INT TERM`
- Stop test stacks you started with `podman compose down -v`. This also deletes
  the stack's named volumes, so never use it on a stack whose data matters.
- Put any data you want to keep in a named volume.

## Free space

- After container work, run `podman image prune -f` (untagged images only) and
  `podman volume prune -f` (unused anonymous volumes only). Note that
  `podman volume prune -f` permanently deletes unused anonymous volumes: skip
  it if you removed a database container without a named volume and still need
  its data.
- Before a large build, check usage:
  `podman info --format '{{.Store.GraphRootUsed}} of {{.Store.GraphRootAllocated}} bytes'`
- If the Podman store is over 80% full, alert the user before starting a large
  build.

## Confirm with the user first

- `podman system prune`, `podman system reset`, `podman machine rm`
- `podman image prune -a`, `podman volume prune --all`
- removing any container or volume you did not create
