# semrange specification

Sections 1 and 2 (versions and their order) are implemented in `src/version.js`. Sections 3 to 6
(ranges) are implemented in `src/range.js`. Where this document and the code disagree, this
document is right.

In this document *whitespace* means spaces and tabs. Wherever whitespace is allowed, any amount of
it is.

## 1. Versions

A *version* is written `MAJOR.MINOR.PATCH`, optionally followed by `-PRERELEASE`, optionally
followed by `+BUILD`.

- `MAJOR`, `MINOR` and `PATCH` are decimal integers without leading zeros (`0` is allowed, `00` and
  `01` are not), at most `Number.MAX_SAFE_INTEGER`.
- `PRERELEASE` is one or more identifiers separated by dots. An identifier is a non-empty run of
  ASCII letters, digits and hyphens. An identifier made only of digits is *numeric* and must not
  have leading zeros (`rc.0` and `rc.10` are fine, `rc.01` is not).
- `BUILD` is one or more identifiers separated by dots, each a non-empty run of ASCII letters,
  digits and hyphens; leading zeros are allowed in build identifiers.
- One leading `v` is allowed: `v1.2.3` is the version `1.2.3`.
- Whitespace before and after the version is ignored.

Anything else is not a version: `1.2`, `1.2.3.4`, `01.2.3`, `1.2.3-`, `1.2.3-rc.01`, `=1.2.3`,
`vv1.2.3`, `1.2.3 beta`.

The *normal form* of a version is its text without the `v`, the build and the surrounding
whitespace: the normal form of `v1.2.3-rc.1+build.5` is `1.2.3-rc.1`.

## 2. Order

Versions are ordered by *precedence*:

1. Compare `MAJOR`, then `MINOR`, then `PATCH`, numerically.
2. When those are equal, a version without a prerelease is higher than one with a prerelease:
   `1.0.0-rc.1` < `1.0.0`.
3. When both have a prerelease, compare their identifiers from left to right; the first identifier
   that differs decides:
   - two numeric identifiers compare numerically: `rc.9` < `rc.10`;
   - two non-numeric identifiers compare by ASCII order: `alpha` < `beta`, `RC` < `rc`;
   - a numeric identifier is lower than a non-numeric one: `alpha.1` < `alpha.beta`.

   When every identifier of the shorter prerelease equals the start of the longer one, the shorter
   is lower: `alpha` < `alpha.1`.
4. Build metadata is ignored: `1.2.3+a` and `1.2.3+b` have the same precedence.

## 3. Range syntax

A *range* is a string made of one or more *sets* separated by `||`. Whitespace around `||` is
optional, and whitespace at the start and end of the range is ignored.

A set is one of:

- **empty**: nothing, or only whitespace;
- a **hyphen range** `A - B`: two partial versions (below) with whitespace on both sides of the
  `-`. A set that contains a `-` with whitespace on both sides is a hyphen range and must be
  exactly that: `1.2.3 - 2.3.4 - 3` and `>=1.2.3 - 2` are invalid. Without the whitespace a
  hyphen starts a prerelease: `1.2.3-2.3.4` is the single version `1.2.3-2.3.4`;
- one or more **comparators** separated by whitespace.

A comparator is an optional operator followed by a partial version. The operators are `<`, `<=`,
`>`, `>=`, `=`, `~` and `^`. Whitespace is allowed between an operator and its version: `>= 1.2.3`
is the same comparator as `>=1.2.3`, and `^ 1.2` the same as `^1.2`. An operator must be followed
by a version: `>=1.2.3 <` is invalid, and so are `>>1.2.3`, `=>1.2.3` and `^~1.2.3`.

A *partial version* is a version (section 1) whose parts may be wildcards or missing:

- It has one, two or three parts separated by dots: `1`, `1.2`, `1.2.3`. Each part is a number (as
  in section 1) or a wildcard: `x`, `X` or `*`.
- A part after a wildcard must be a wildcard too: `1.x.x` and `1.*` are fine; `1.x.3` and `*.2` are
  invalid.
- A prerelease and a build are allowed only after three numeric parts: `1.2.3-beta+5` is fine;
  `1.2-beta` and `1.2.x-beta` are invalid.
- One leading `v` is allowed before a numeric first part: `v1.2`.

A partial version with three numeric parts is *full*. A missing part means the same as a
wildcard: `1.2` is `1.2.x`, `1` is `1.x.x`, and `*`, `x` and `X` alone mean any version.

A string that does not follow these rules is not a valid range.

## 4. Meaning

Every comparator stands for one or two *primitive comparators*: an operator `<`, `<=`, `>`, `>=`
or `=` with a full version. In the tables, `M`, `m` and `p` are the numbers of a partial version
and `-pre` is its prerelease, when it has one.

### Operators with a full version

`<V`, `<=V`, `>V`, `>=V` and `=V` stand for themselves. A full version without an operator means
`=V`.

### Operators with a partial version (X-ranges)

| Comparator | Primitive comparators |
|---|---|
| `*` or `=*` (also `x` and `X`) | `>=0.0.0` |
| `M` or `=M` | `>=M.0.0 <(M+1).0.0` |
| `M.m` or `=M.m` | `>=M.m.0 <M.(m+1).0` |
| `>=*` | `>=0.0.0` |
| `>=M` | `>=M.0.0` |
| `>=M.m` | `>=M.m.0` |
| `>*` | `<0.0.0` (no version satisfies it) |
| `>M` | `>=(M+1).0.0` |
| `>M.m` | `>=M.(m+1).0` |
| `<*` | `<0.0.0` (no version satisfies it) |
| `<M` | `<M.0.0` |
| `<M.m` | `<M.m.0` |
| `<=*` | `>=0.0.0` |
| `<=M` | `<(M+1).0.0` |
| `<=M.m` | `<M.(m+1).0` |

### Tilde

| Comparator | Primitive comparators |
|---|---|
| `~*` | `>=0.0.0` |
| `~M` | `>=M.0.0 <(M+1).0.0` |
| `~M.m` | `>=M.m.0 <M.(m+1).0` |
| `~M.m.p-pre` | `>=M.m.p-pre <M.(m+1).0` |

### Caret

A caret allows the changes that keep the left-most non-zero part of the version:

| Comparator | Primitive comparators |
|---|---|
| `^*` | `>=0.0.0` |
| `^M` | `>=M.0.0 <(M+1).0.0`, also when `M` is 0 |
| `^M.m` when `M` > 0 | `>=M.m.0 <(M+1).0.0` |
| `^0.m` | `>=0.m.0 <0.(m+1).0`, also when `m` is 0 |
| `^M.m.p-pre` when `M` > 0 | `>=M.m.p-pre <(M+1).0.0` |
| `^0.m.p-pre` when `m` > 0 | `>=0.m.p-pre <0.(m+1).0` |
| `^0.0.p-pre` | `>=0.0.p-pre <0.0.(p+1)` |

In the tilde and caret tables `-pre` is kept on the lower bound when the version has a prerelease;
the upper bound never has one.

### Hyphen ranges

`A - B` stands for the comparators of `>=A` followed by those of `<=B`, each read with the tables
above: `1.2.3 - 2.3.4` is `>=1.2.3 <=2.3.4`, `1.2 - 2.3.4` is `>=1.2.0 <=2.3.4`, `1.2.3 - 2.3` is
`>=1.2.3 <2.4.0` and `1.2.3 - 2` is `>=1.2.3 <3.0.0`.

### Empty sets and build metadata

An empty set stands for `>=0.0.0`. Build metadata in a range is ignored: `=1.2.3+5` is `=1.2.3`.

## 5. Matching

A version V *satisfies a set* when both hold:

1. V satisfies every primitive comparator of the set, comparing by precedence (section 2): `<W`
   means lower than W, `=W` means the same precedence as W, and so on.
2. When V has a prerelease, at least one primitive comparator of the set has a version that has a
   prerelease *and the same `MAJOR.MINOR.PATCH` as V*. So `1.3.0-beta` satisfies neither `^1.2.3`
   (`>=1.2.3 <2.0.0`) nor `*`, while `1.2.3-beta.3` satisfies `^1.2.3-beta.2` and `1.2.4-beta`
   does not.

V *satisfies a range* when it satisfies at least one of its sets.

## 6. API

### `parseRange(range)`

Returns the primitive comparators of `range`: an array with one entry per set, in the order of the
range. Each entry is an array of strings, one per primitive comparator, written as its operator
followed by the normal form of its version: `'>=1.2.3'`, `'<2.0.0'`, `'=1.2.3-rc.1'`. The operator
is always written, `=` included.

The primitive comparators of a set come in the order of the comparators they stand for, and the two
of one comparator in the order the tables give (the lower bound first). Nothing is simplified,
merged or removed: `>=1.0.0 >=1.0.0` gives two comparators.

```js
parseRange('^1.2.3 || 1.2.x'); // [['>=1.2.3', '<2.0.0'], ['>=1.2.0', '<1.3.0']]
parseRange('1.2.3');           // [['=1.2.3']]
parseRange('');                // [['>=0.0.0']]
```

Throws a `TypeError` when `range` is not a string or not a valid range.

### `satisfies(version, range)`

Whether `version` satisfies `range` (section 5): `true` or `false`.

`range` is checked first: when it is not a string or not a valid range, a `TypeError` is thrown,
whatever `version` is. When `version` is not a string or not a valid version, the result is
`false`; no error is thrown.

### `maxSatisfying(versions, range)`

The element of the array `versions` with the highest precedence among those that satisfy `range`,
or `null` when none does. The element is returned exactly as it is in the array, not in normal
form. When several satisfying elements have the same precedence, the first of them in the array is
returned. Elements that are not strings or not valid versions are skipped.

`range` is checked first, as in `satisfies`. A `TypeError` is thrown when `versions` is not an
array.
