# A workspace to try AmyRepo on

Two apps that need a shared library, a library with a generated file, tests, servers that never end, and browser tests that need
one of them. `../amyrepo.test.amy` changes one file at a time and compares the plan with one that was written down by hand.

- `shop` imports `@example/ui` through `tsconfig.base.json`, and `@example/api` as a package.
- `admin` only imports `@example/ui`.
- `api` makes `src/generated/routes.ts` from `routes.json` before it is built or tested.
- `e2e` opens the running `shop`.
