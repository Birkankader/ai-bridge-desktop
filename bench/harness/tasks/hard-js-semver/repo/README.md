# semrange

Semantic versions and version ranges for tools that pick a package version: parse and compare
versions, and decide which versions a range such as `^1.2.3 || >=2.5.0 <3` allows. No
dependencies; Node.js 18 or later.

```js
const { satisfies, maxSatisfying, compareVersions } = require('semrange');

satisfies('1.4.2', '^1.2.3');                          // true
maxSatisfying(['1.2.3', '1.4.0', '2.0.0'], '~1.2 || 1.4.x'); // '1.4.0'
compareVersions('1.0.0-rc.9', '1.0.0-rc.10');           // -1
```

The rules are in [SPEC.md](./SPEC.md); the code follows it, and where they disagree the
specification is right. The syntax of ranges is close to npm's, but `SPEC.md` is self-contained:
read it rather than assuming npm's behaviour.

## API

| Function | Module | What it does |
|---|---|---|
| `parseVersion(text)` | `src/version.js` | A version object, or `null` for anything that is not a version |
| `compareVersions(a, b)` | `src/version.js` | `-1`, `0` or `1` by precedence |
| `formatVersion(version)` | `src/version.js` | The normal form of a version object |
| `parseRange(range)` | `src/range.js` | The primitive comparators of a range, one array per set |
| `satisfies(version, range)` | `src/range.js` | Whether a version is in a range |
| `maxSatisfying(versions, range)` | `src/range.js` | The highest version of a list that is in a range |

Everything is exported from `src/index.js`.

## Development

    npm test

The tests use Node's own test runner (`node --test`); there is nothing to install.
