// Writes the tables at the end of browsers.amy from the data of MDN:   node apps/amybuild/browsers.mjs [data.json]
// Without a file it is loaded from unpkg.com. Which feature is what in that data is in the lists below.
import { readFileSync, writeFileSync } from 'node:fs'

// Name in `Feature`, year of the standard that has it (0: none), and where it is in the data. All of them have to be there.
// With `~`, a browser that MDN says knows it only in part counts too: Safari 15 stops at one that two modules import at once.
const js = `
ArrowFunctions 2015 functions.arrow_functions
Classes 2015 classes
DefaultParameters 2015 functions.default_parameters
Destructuring 2015 operators.destructuring
ForOf 2015 statements.for_of
Generators 2015 statements.generator_function
LetConst 2015 statements.let statements.const
NewTarget 2015 operators.new_target
ObjectExtensions 2015 operators.object_initializer.computed_property_names operators.object_initializer.shorthand_method_names operators.object_initializer.shorthand_property_names
RestParameters 2015 functions.rest_parameters
SpreadInArrays 2015 operators.spread.spread_in_arrays
SpreadInCalls 2015 operators.spread.spread_in_function_calls
TemplateLiterals 2015 grammar.template_literals
UnicodeEscapes 2015 grammar.unicode_point_escapes
RegexUnicode 2015 builtins.RegExp.unicode
RegexSticky 2015 builtins.RegExp.sticky
Exponent 2016 operators.exponentiation operators.exponentiation_assignment
AsyncFunctions 2017 statements.async_function
TrailingCommaInParameters 2017 grammar.trailing_commas.trailing_commas_in_functions
AsyncGenerators 2018 statements.async_generator_function
ForAwait 2018 statements.for_await_of
ObjectRest 2018 operators.destructuring.rest_in_objects
ObjectSpread 2018 operators.spread.spread_in_object_literals
TemplateRevision 2018 grammar.template_literals.template_literal_revision
RegexDotAll 2018 builtins.RegExp.dotAll
RegexLookbehind 2018 regular_expressions.lookbehind_assertion
RegexNamedGroups 2018 regular_expressions.named_capturing_group
RegexUnicodeProperties 2018 regular_expressions.unicode_character_class_escape
OptionalCatch 2019 statements.try_catch.optional_catch_binding
BigInt 2020 builtins.BigInt
DynamicImport 2020 operators.import
ExportStarAs 2020 statements.export.namespace
ImportMeta 2020 operators.import_meta
NullishCoalescing 2020 operators.nullish_coalescing
OptionalChaining 2020 operators.optional_chaining
LogicalAssignment 2021 operators.logical_and_assignment operators.logical_or_assignment operators.nullish_coalescing_assignment
NumericSeparators 2021 grammar.numeric_separators
ClassFields 2022 classes.public_class_fields
ClassStaticFields 2022 classes.static.class_fields
ClassStaticBlocks 2022 classes.static.initialization_blocks
PrivateFields 2022 classes.private_class_fields
PrivateMethods 2022 classes.private_class_methods
PrivateIn 2022 classes.private_class_fields_in
TopLevelAwait~ 2022 operators.await.top_level
ArbitraryModuleNames 2022 statements.import.arbitrary_module_namespace_identifier_names statements.export.arbitrary_module_namespace_identifier_names
RegexIndices 2022 builtins.RegExp.hasIndices
Hashbang 2023 grammar.hashbang_comments
RegexSets 2024 builtins.RegExp.unicodeSets
ImportAttributes 2025 statements.import.import_attributes
RegexModifiers 2025 regular_expressions.modifier
RegexDuplicateNames 2025 regular_expressions.named_capturing_group.duplicate_named_capturing_groups
Using 2026 statements.using
AwaitUsing 2026 statements.await_using
ImportDefer 0 statements.import.defer
ImportSource 0 statements.import.import_source
Decorators 0`
const css = `
Nesting selectors.nesting
IsSelector selectors.is
WhereSelector selectors.where
HasSelector selectors.has
NotList selectors.not.selector_list
DirSelector selectors.dir
LangList selectors.lang.argument_list
FocusVisible selectors.focus-visible
FocusWithin selectors.focus-within
AnyLink selectors.any-link
PartSelector selectors.part
Fullscreen selectors.fullscreen
Placeholder selectors.placeholder
Backdrop selectors.backdrop
Autofill selectors.autofill
ReadOnly selectors.read-only selectors.read-write
FileSelectorButton selectors.file-selector-button
Selection selectors.selection
PlaceholderShown selectors.placeholder-shown
Marker selectors.marker
Host selectors.host
Slotted selectors.slotted
Defined selectors.defined
Modal selectors.modal
PopoverOpen selectors.popover-open
UserValid selectors.user-valid selectors.user-invalid
OpenSelector selectors.open
State selectors.state
CaseInsensitive selectors.attribute.case_insensitive_modifier
Keyframes at-rules.keyframes
MediaRange at-rules.media.range_syntax
MediaResolution at-rules.media.resolution
Supports at-rules.supports
Layer at-rules.layer
Container at-rules.container
Scope at-rules.scope
StartingStyle at-rules.starting-style
CustomMedia
HexAlpha types.color.rgb_hexadecimal_notation.alpha_hexadecimal_notation
SpaceColors types.color.rgb.space_separated_parameters types.color.hsl.space_separated_parameters
Hwb types.color.hwb
Lab types.color.lab types.color.lch
Oklab types.color.oklab types.color.oklch
ColorFunction types.color.color
ColorMix types.color.color-mix
RelativeColors types.color.rgb.relative_syntax types.color.oklch.relative_syntax types.color.lab.relative_syntax
LightDark types.color.light-dark
ViewportUnits types.length.viewport_percentage_units_dynamic types.length.viewport_percentage_units_small types.length.viewport_percentage_units_large
ContainerUnits types.length.container_query_length_units
MinMax types.min types.max
Trigonometry types.sin types.cos types.atan2 types.sqrt types.pow types.hypot
Rounding types.round types.mod types.rem
Clamp types.clamp
Calc types.calc
CustomProperties properties.custom-property
TwoPlaceGradients types.gradient.linear-gradient.doubleposition types.gradient.radial-gradient.doubleposition
ConicGradients types.gradient.conic-gradient
Gradients types.gradient.linear-gradient
ImageSet types.image.image-set
CrossFade types.image.cross-fade
Inset properties.inset
LogicalInset properties.inset-inline properties.inset-inline-start properties.inset-block-start
LogicalMargin properties.margin-inline-start properties.margin-block-start
LogicalMarginShorthand properties.margin-inline properties.margin-block
LogicalPadding properties.padding-inline-start properties.padding-block-start
LogicalPaddingShorthand properties.padding-inline properties.padding-block
LogicalBorder properties.border-inline-start properties.border-block-start
LogicalBorderShorthand properties.border-inline properties.border-block properties.border-inline-color
LogicalRadius properties.border-start-start-radius
LogicalSize properties.inline-size properties.block-size properties.min-inline-size properties.max-inline-size
LogicalTextAlign properties.text-align.start properties.text-align.end
FlexGap properties.gap.flex_context
Gap properties.gap
PlaceContent properties.place-content
PlaceItems properties.place-items
PlaceSelf properties.place-self
OverflowTwoValues properties.overflow.multiple_keywords
OverflowClip properties.overflow.clip
BackgroundClipText properties.background-clip.text
BorderImage properties.border-image
DisplayTwoValues properties.display.multi-keyword_values
Flex properties.display.flex
AspectRatio properties.aspect-ratio
IndividualTransforms properties.rotate properties.scale properties.translate
MaskComposite properties.mask-composite
Mask properties.mask
FontWeightNumber properties.font-weight.number
SystemUi properties.font-family.system-ui
Sticky properties.position.sticky
FitContent properties.width.fit-content
MinMaxContent properties.width.max-content properties.width.min-content
Stretch properties.width.stretch
TextDecorationShorthand properties.text-decoration.includes_color-and-style
TextDecorationThickness properties.text-decoration.includes_thickness
TransitionBehavior properties.transition-behavior`
// In the order of `Browser`. A version is 1000 times the first number and the second; 0 is never.
const browsers = ['chrome', 'edge', 'firefox', 'safari', 'safari_ios', 'opera', 'samsunginternet_android', 'webview_android', 'ie', 'nodejs', 'deno']

const path = process.argv[2]
const data = JSON.parse(path ? readFileSync(path, 'utf8') : await (await fetch('https://unpkg.com/@mdn/browser-compat-data/data.json')).text())
const versionOf = text => { if (typeof text !== 'string' || text === 'preview') return 0; const [a, b = 0] = text.replace('≤', '').split('.').map(Number); return a * 1000 + b }
const nodeOf = (root, path) => path.split('.').reduce((o, k) => o?.[k], root) ?? (() => { throw new Error(`the data has no ${path}`) })()
const isPlain = entry => !entry.flags && !entry.prefix && !entry.alternative_name && !entry.partial_implementation && !entry.version_removed
/** The first version from which on a browser knows it as `fits` says. */
const since = (support, browser, fits) => {
  const all = [support[browser] ?? []].flat().filter(fits).map(x => versionOf(x.version_added)).filter(x => x > 0)
  return all.length ? Math.min(...all) : 0
}
const rowOf = (root, paths, isEnough = isPlain) => browsers.map(browser => {
  const all = paths.map(path => since(nodeOf(root, path).__compat.support, browser, isEnough))
  return all.length === 0 || all.includes(0) ? 0 : Math.max(...all)
})
const names = [], rows = [], years = []
for (const line of js.trim().split('\n')) { const [name, year, ...paths] = line.split(' '); names.push(name.replace('~', '')); years.push(year); rows.push(rowOf(data.javascript, paths, name.endsWith('~') ? entry => isPlain({ ...entry, partial_implementation: false, version_removed: false }) : isPlain)) }
const count = names.length
for (const line of css.trim().split('\n')) { const [name, ...paths] = line.split(' '); names.push(name); rows.push(rowOf(data.css, paths)) }

// Properties that some browser only knew with a prefix. Only the browsers for which that is still possible.
const prefixed = []
for (const [name, node] of Object.entries(data.css.properties).sort((a, b) => a[0] < b[0] ? -1 : 1)) {
  const support = node.__compat?.support
  if (!support || name.startsWith('-')) continue
  const plain = browsers.map(browser => since(support, browser, isPlain))
  const lists = ['-webkit-', '-moz-', '-ms-', '-o-'].map(prefix => browsers.map(browser => {
    const from = since(support, browser, e => !e.flags && e.prefix === prefix)
    return plain.includes(from) && from === plain[browsers.indexOf(browser)] ? 0 : from
  }))
  lists.forEach((list, i) => { if (list.some(x => x > 0)) prefixed.push(`{ name: "${name}", prefix: "${['-webkit-', '-moz-', '-ms-', '-o-'][i]}", from: [${list}], plain: [${plain}] }`) })
}

const file = new URL('browsers.amy', import.meta.url)
const text = readFileSync(file, 'utf8')
const mark = '// Made by browsers.mjs'
const wrap = list => list.reduce((out, x) => { const last = out[out.length - 1]; if (last !== undefined && last.length + x.length < 118) out[out.length - 1] = `${last}, ${x}`; else out.push(x); return out }, []).join(',\n  ')
writeFileSync(file, `${text.slice(0, text.indexOf(mark))}${mark} from the data of MDN of ${data.__meta.timestamp.slice(0, 10)}, version ${data.__meta.version}. Do not change by hand.

/// The first ${count} are JavaScript, the others CSS.
export enum Feature {
  ${wrap(names)}
}
/// Year of the standard for each feature of JavaScript, 0 if there is none.
const YEARS: i64[] = [${wrap(years)}]
/// The first version of each \`Browser\` that knows a feature, 0 if none does.
const SINCE: i64[][] = [
${rows.map((row, i) => `  [${row}], // ${names[i]}`).join('\n')}
]
/// Properties with a prefix: the first version that knows them with it, and without it.
const PREFIXES: Prefixed[] = [
  ${prefixed.join(',\n  ')}
]
`)
