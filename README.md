<p align="center">
  <img src="assets/rimprobe.svg" alt="Rimprobe" width="860">
</p>

<h1 align="center">Rimprobe</h1>

Rimprobe is a native Windows graphing calculator for complex quantities. A number is a complex value with a physical dimension and an uncertainty, held in coherent SI units. A dimension mismatch is therefore found where the operation happens, and reported with its column, rather than read off a wrong result.

The application provides a console with a line history, imported data sets with a cell by cell comparison, a tail to head vector sum, a 2D graph of curves, relations and regions, and a 3D scene of surfaces. Integrals, derivatives and searches are numerical. Each returns the error estimate of its method as the uncertainty of its result.

![The console holds an impedance with its unit and uncertainty, a cancellation note and an error with its column.](assets/img/console.png)

## Features

- **Numbers:** complex values with a dimension of rational SI exponents and a first order uncertainty, printed with engineering prefixes in Cartesian or polar form.
- **Language:** juxtaposition as multiplication, `+/-`, units with SI prefixes, variables, functions with lexical scope, conditions, chained comparisons, lists and points of the plane or of space.
- **Numerical forms:** three integrals, sums, products, a derivative, a root search and two extremum searches, each with an error estimate.
- **RF functions:** reflection coefficient, return loss, standing wave ratio, decibel levels, dBm, wavelength, skin depth and the nearest E series value.
- **Console:** line history, a preview of the line being typed, a note where cancellation lost digits, and errors that state their column.
- **Data sets:** delimited tables, logs of complex values and Touchstone version 1 files, read in either time convention and addressed from expressions.
- **Comparison:** relative or absolute deviation of every cell against a reference set, judged against a tolerance and coloured by its share of it.
- **Vector sum:** the rows of a column or the cells of a row drawn tail to head on the complex plane, with the closing vector as the sum.
- **Graph:** explicit, inverse, parametric and polar curves, implicit curves, filled regions, tangents, areas, sliders, probes, an inset, and special points refined by a search.
- **Scene:** surfaces over a rectangle or over two parameters, implicit surfaces, planes, curves and points of space, with level lines, intersections and a colour by expression.
- **Evaluation:** a counted budget for every line, samples taken on a pool of threads, and pictures that do not depend on the number of threads.
- **Interface:** application-rendered window chrome, per-monitor DPI scaling, keyboard traversal, numeric entry, selectable presentation modes, frames on demand and retained INI settings.

Nothing is found symbolically. Matrices, correlated uncertainties, Touchstone version 2 and network files of more than two ports are unsupported. Console variables and the line history have process lifetime; the rows of the graph and of the scene are stored in the settings file.

## Requirements and launch

| Component | Use |
|---|---|
| 64-bit Windows | Native window, clipboard, file drop and installed fonts |
| Rust toolchain with a Windows target | Compilation and linkage |
| Vulkan loader and a suitable device driver | Rendering of the interface and the scene |

The crate has no build script and needs no shader compiler: both shader pairs are assembled into SPIR-V words at run time. The manifest declares no minimum compiler version. The lock file uses format 4, which Cargo reads from 1.78 on.

The renderer needs the surface, Win32 surface and swapchain extensions and a queue family that offers graphics and compute together. Presentation may use that family or another one. A discrete device is preferred; `device_index` and `device_name` in the `render` section override the choice.

Settings are read from `rimprobe.ini` in the working directory before the window, the Vulkan instance and the font atlas exist. A missing file is created with defaults. The executable takes no arguments. It is a console subsystem program: started from Explorer it opens a console beside its window, which carries the log.

## Views

| View | Contents |
|---|---|
| **Console** | Line history, prompt with preview, notation, variables, functions and the data panel |
| **Data** | Summary of the selected set and its table |
| **Compare** | Selected set against a reference, cell by cell |
| **Vectors** | Tail to head sum of the terms of a row or a column |
| **Graph** | List of rows and the plane they are drawn on |
| **Scene** | List of rows and the box they are drawn in |
| **Settings** | Interface, display and computation pages |

A file dropped onto the window is imported in every view. The rows of the graph that set a name are lines of the session whichever view is on screen.

### Interface controls

- **Sliders:** dragging, the wheel, arrow keys, and Page Up / Page Down for ten displayed steps. Shift is fine, Ctrl coarse, Shift + Ctrl extra fine. A double click on the number opens it for typing.
- **Tab / Shift + Tab:** keyboard traversal. Enter or Space operates a focused control.
- **Text lines:** selection by pointer or Shift with a movement key, Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V, and Ctrl+Z with Ctrl+Y or Ctrl+Shift+Z for the edits of the line.
- **Prompt:** Enter runs the line, Up and Down step through earlier lines, Escape clears the line. Ctrl+C with nothing selected copies the newest result.
- **Lists of the graph and the scene:** Ctrl+Z takes the newest change of the list back; Ctrl+Y or Ctrl+Shift+Z repeats it.

## Numbers

A value holds a complex number in the coherent SI unit of its dimension, the dimension itself and one non negative real for its uncertainty. A quantity entered as `10 nH` and one entered as `1e-8 H` are the same value. A result that is not finite is reported as an error instead of being returned.

A few lines with the default notation, as Copy all writes them:

```text
R = 50 +/- 0.5 ohm
    R = 50 +/- 0.5 ohm
L = 10 nH
    L = 10 nH
Z = R + j 2 pi 100 MHz L
    Z = (50 + 6.2832j) +/- 0.5 ohm
C = 1 pF
    C = 1 pF   (hides the unit C)
1 + 1e-7 - 1
    1e-7   (cancellation lost 7 digits)
1.01 ~ 1
    1 %, 0 deg
1 m + 1 s
    column 5: cannot add a quantity in m and a quantity in s
```

### Dimension

A dimension is the exponents of the seven SI base quantities. Exponents are rational and stored in twelfths, which holds halves, thirds, quarters and sixths exactly and leaves room for whole exponents up to ten in magnitude. `(4 m^2)^0.5` is `2 m`. `(1 m)^0.3` is refused, because m^0.3 names no unit. The transcendental functions refuse an argument that carries a dimension.

### Uncertainty

The uncertainty is the radius of a disc around the value in the complex plane, in the unit of the value. `+/-` attaches it. Propagation is first order and treats operands as uncorrelated:

$$
u_{a\pm b}=\sqrt{u_a^2+u_b^2},
\qquad
u_{ab}=\sqrt{\left(u_a|b|\right)^2+\left(u_b|a|\right)^2},
\qquad
u_{f(a)}=u_a\left|f'(a)\right|.
$$

One radius suffices because an analytic function maps a small disc onto a disc scaled by the modulus of its derivative. An expression that uses one uncertain quantity twice is misjudged: `x - x` reports the square root of two times the radius of x rather than nought. `refl` is overstated for the same reason. The built in constants are carried as exact, and a point carries no uncertainty.

### Cancellation

Every addition and subtraction of a line is measured for the digits it loses:

$$
d=\log_{10}\frac{\max(|a|,|b|)}{|a\pm b|},
\qquad 0\leq d\leq 16.
$$

A line whose worst operation lost six digits or more says so after its value. A sum over an index is measured over its terms the same way. A result of exactly zero reports no loss.

### Notation

Cartesian output can be typed back in and gives the same value to the shown precision. Polar output is for reading: `5 ohm < 53.13 deg` uses the angle sign of engineering texts, which the grammar reads as a comparison.

- **Digits:** three to fifteen significant digits, six by default. An uncertainty is printed with two.
- **Prefixes:** a value with a named unit is scaled so its mantissa lies between one and a thousand, from atto to tera.
- **Complex parts:** both are rounded to the decimal place the larger one needs. A part that rounds to nought there is residue and is not printed: `exp(i pi)` reads -1.
- **Imaginary unit:** `i` or `j` in output. Input accepts both.
- **Lists:** a history line writes eight items and states the length; a copied value is written out in full.

A frequency prints as `s^-1`. The hertz is accepted but not printed, because an angular frequency has the same dimension and printing it in hertz would misstate it by a factor of two pi.

## Language

```text
statement  := name '=' [expr] | name '(' name (',' name)* ')' '=' expr
            | expr ['~' expr]
expr       := both ('or' both)*
both       := negation ('and' negation)*
negation   := 'not' negation | relation
relation   := sum (('<' | '<=' | '>' | '>=' | '==' | '!=') sum)*
sum        := product (('+' | '-') product)*
product    := signed (('*' | '/') signed)*
signed     := ('+' | '-')* juxtaposed
juxtaposed := uncertain uncertain*
uncertain  := power ['+/-' power]
power      := primary ['^' ('+' | '-')* power]
primary    := atom ('[' expr ']')*
atom       := number | name | function '(' expr (',' expr)* ')' | '(' expr ')'
            | '(' expr ',' expr [',' expr] ')' | '{' [expr (',' expr)*] '}'
            | name '[' expr [',' expr] ']'
            | binder '(' expr ',' name (',' expr)* ')'
            | 'if' '(' expr ',' expr ',' expr ')'
            | 'col' '(' name ',' expr ')'
            | '|' expr '|'
```

Writing two operands side by side multiplies them and binds tighter than `*` and `/`. That is what makes units read naturally: `10 m / 2 s` is five metres per second and `1 / 2 pi` is one over two pi. The uncertainty operator binds tighter still, so `50 +/- 0.5 ohm` is the resistance. An exponent takes no juxtaposition, so `m^2 kg s^-3` is three factors. Two number literals side by side are refused: that is a missing operator far more often than a product.

| Line | Effect |
|---|---|
| `expr` | Evaluates and keeps the value in `ans` |
| `name = expr` | Sets a variable |
| `name =` | Removes a variable or a function |
| `name(x, y) = expr` | Defines a function of up to eight parameters |
| `a ~ b` | Compares two values: relative difference in percent and phase in degrees |

- **Names:** a name is resolved as a variable first, a built in constant second and a unit last. A variable may hide a unit, which is deliberate: `C`, `Zs`, `Ts` and `Gm` are all unit symbols with a prefix. The answer to such an assignment says so. Constants and function names cannot be assigned.
- **Calls:** a name followed by a parenthesis is a call when it names a function, and a product otherwise. `min` is the function before a parenthesis and the minute anywhere else.
- **Functions:** scope is lexical. A definition may call itself and functions defined later. A change that would leave another definition unparsable is refused.
- **Conditions:** a relation yields one for true and nought for false. A chain such as `0 < x < 1` holds when every link does. `and`, `or`, `not` and `if` are lazy.
- **Lists and points:** braces enclose a list; parentheses around two or three expressions are a point. Arithmetic and functions go through a list item by item. Two points are multiplied through `dot` or `cross` only. An index in brackets counts from one.
- **Bars:** two bars around an expression are `abs` of it.
- **Pasted text:** the typographic minus, the multiplication dot and cross, the plus-minus sign, the signs for at most, at least and not equal, and the omega and micro signs are read as their ASCII spellings.

### Names of the language

| Group | Names |
|---|---|
| Constants | `pi`, `e`, `i`, `j`, `c0`, `mu0`, `eps0`, `eta0` |
| Elementary | `sqrt`, `exp`, `ln`, `log10`, `log`, `root` |
| Circular and hyperbolic | `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `sinh`, `cosh`, `tanh` |
| Complex | `abs`, `arg`, `re`, `im`, `conj`, `polar` |
| Real | `floor`, `ceil`, `round`, `sign`, `mod`, `min`, `max` |
| Levels | `db`, `db10`, `undb`, `dbm`, `fromdbm` |
| RF | `refl`, `rl`, `vswr`, `wavelength`, `skin_depth`, `eseries` |
| Lists and points | `len`, `total`, `range`, `seq`, `dot`, `cross`, `col` |
| Binding forms | `quad`, `quad_ends`, `quad_pv`, `sum`, `prod`, `diff`, `solve`, `argmin`, `argmax` |

Units: `m`, `g`, `s`, `A`, `K`, `mol`, `cd`, `Hz`, `N`, `Pa`, `J`, `W`, `C`, `V`, `F`, `ohm`, `S`, `Wb`, `T`, `H` and `eV` take every SI prefix from yocto to yotta, with `u` for micro. `rad`, `deg`, `min`, `h`, `in`, `ft` and `mil` take none. An exact symbol wins over a prefixed reading, so `min` is the minute and `cd` the candela.

In degree mode the angle arguments of `sin`, `cos`, `tan` and `polar` and the results of `asin`, `acos`, `atan`, `atan2` and `arg` are degrees. A whole number of quarter turns is exact there: `sin(180)` is nought and `tan(90)` is refused as a pole.

### RF functions

$$
\Gamma=\frac{Z-Z_0}{Z+Z_0},
\qquad
\mathrm{RL}=-20\log_{10}|\Gamma|,
\qquad
\mathrm{VSWR}=\frac{1+|\Gamma|}{1-|\Gamma|},
$$

$$
\lambda=\frac{v\,c_0}{f},
\qquad
\delta=\sqrt{\frac{1}{\pi f\mu_0\sigma}}.
$$

`refl(Z, Z0)` gives the coefficient; `rl` and `vswr` take it. `wavelength(f, v)` takes a velocity factor, which is one in vacuum. `skin_depth(f, sigma)` is for a conductor that is not magnetic: `skin_depth(1 MHz, 58 MS / m)` is about 66 micrometres. `dbm` takes a power and `fromdbm` gives one. `eseries(x, n)` is the nominal value of E6, E12, E24, E48, E96 or E192 nearest to x by ratio, with the unit kept.

## Numerical forms

Each form names its variable as the second argument, as in `quad(x^2, x, 0, 1)`. The variable is local to the form. Limits may carry a unit, which the result accounts for.

| Form | Method | Note |
|---|---|---|
| `quad(f, x, a, b)` | Adaptive Gauss-Kronrod with seven and fifteen points | For integrands smooth on the closed interval |
| `quad_ends(f, x, a, b)` | Tanh-sinh rule | Absorbs logarithmic and root singularities at the limits |
| `quad_pv(f, x, a, b, c)` | Cauchy principal value | One simple pole at c, strictly between the limits |
| `diff(f, x, at)` | Ridders' extrapolation of central differences | Up to twenty evaluations; a first step may be stated |
| `solve(f, x, a, b)` | A grid of 64 steps, then Brent's method | Returns the first change of sign |
| `argmin`, `argmax` | The same grid, then golden section | Finds one local extremum |
| `sum`, `prod` | A whole index between two limits | Up to a million values |

The integration method is chosen by the operator through the name of the call, because the right one depends on what is known about the integrand and guessing it from samples fails silently. A line that integrated states how many times its integrands were evaluated.

What the searches can miss is stated here because they report no error for it. `solve` does not see a root that leaves the sign unchanged, or a pair of roots inside one grid step. An extremum is located to about the square root of the machine precision, because the function is flat there. A singular end of `quad_ends` is resolved far better when it is zero than when it is some other number.

A line may spend two million counted evaluations: integrand samples, terms, search steps, calls of session functions and list items. Nested forms multiply their counts, and a line that needs more fails with a message.

## Console

The history keeps the answer of every line beside its text, so a change of notation reformats what is already on screen. Each entry has a button that takes its line into the prompt and one that copies its value.

Under the prompt stands a preview of what the line would give. It follows every edit with a hundredth of the budget of a line, and shows nothing for a line that needs more. A failed entry shows its input in the error colour from the place of the failure on.

The side panel sets the notation and the unit of angles, lists variables and functions, and holds the data panel.

## Data sets

A set is a named table of complex columns. Every column has one dimension and holds its values in the coherent SI unit of that dimension. A set is imported by dropping a file onto the window or from the clipboard. Files above 64 MiB are refused.

| Layout | Recognised by | Rules |
|---|---|---|
| Log | Values printed as `Complex[real=1.0, imaginary=-2.0]` | Every line with such a value is a row; everything else on it is ignored |
| Delimited table | Anything else | The delimiter is the first of tab, semicolon and comma on the first line, or blank space |
| Touchstone version 1 | An extension of `s`, a port count and `p` | One or two ports; S, Y or Z parameters in RI, MA or DB |

- **Headings:** the first line is a heading when its first cell does not start like a number. `f [MHz]` and `Z (ohm)` give a name and a unit. A unit the calculator does not know stays part of the name.
- **Cells:** a cell is a number or any expression, such as `50+5j` or `10 nH`. Without a heading unit the first row fixes the dimension of its column.
- **Decimal comma:** with a tab or a semicolon as delimiter, a lone comma in a cell is read as a decimal point.
- **Touchstone:** the option line defaults are GHz, S, MA and 50 ohm. Z and Y parameters arrive in ohms and siemens. Noise data of a two port file is dropped. H and G parameters and version 2 keywords are refused.

Quoting of delimiters inside a cell is not supported. A log keeps values that are not finite, because it records them on purpose.

### Time convention

A phasor stands for a signal through either `exp(-i w t)` or `exp(+j w t)`, and the two readings of one signal are complex conjugates. A set records the convention it was written in. Values are stored as imported and conjugated on the way out when the set and the reader disagree, so changing either side never alters the stored data. Touchstone files follow `exp(+j w t)` by definition of the format.

### Cells in expressions

`name[row, column]` reads one cell and `col(name, column)` one column as a list, both counted from one and read in the convention of the library. `(col(d, 1), col(d, 2))` is a list of points, which the graph draws.

The panel shows the origin of a set and a hash of its text, so two sets can be told to stem from the same run without comparing their values.

## Comparison

![The comparison colours every cell by its share of the tolerance and names the worst one.](assets/img/compare.png)

Rows and columns of the selected set are matched by position against the reference. Both are read in one convention. A cell whose reference is not zero is judged relatively, and one whose reference is exactly zero absolutely:

$$
\delta_{\mathrm{rel}}=100\,\frac{|a-b|}{|b|}\ \%,
\qquad
\delta_{\mathrm{abs}}=|a-b|,
\qquad
\varphi=\arg\frac{a}{b}.
$$

Every cell is reduced to one ratio, deviation over the tolerance that applies to it. A ratio above one fails. A cell is green at no deviation, amber at the tolerance and red beyond it. A value that is not finite on either side fails, because nothing can be said about its agreement.

- **Tolerances:** relative from 0.01 to 20 percent; absolute in the coherent SI unit of whichever column the cell is in. A zero tolerance admits an exact match and nothing else.
- **Summaries:** the worst cell with its margin, every column at its worst, and one inspected row cell by cell with both values.
- **Table:** cells show the deviation, the phase or the share of the tolerance; the listing may be cut to the failing rows.
- **Navigation:** buttons move the inspected row to the worst cell and to the next failing row.

Sets that differ in shape or in the dimension of a column are refused.

## Vector sum

![Forty nine phasors of quadratic phase drawn tail to head trace a Cornu spiral, and the closing vector is their sum.](assets/img/vectors.png)

The terms are the rows of one column or the cells of one row of the selected set. The chain starts at the origin; the closing vector is the sum, so terms that ought to cancel show their remainder. A row usually mixes quantities, so in row mode the terms are the columns that share the dimension of the last column.

The view fits the chain until the operator drags it or turns the wheel. Up to sixteen terms are labelled and up to sixty-four get an arrow head. The caption states the sum and the digits its cancellation lost.

## Graph

![The graph marks the maxima and minima of a standing wave, reads two probes a quarter wave apart and shades the area under the curve.](assets/img/graph.png)
![Dynamic](assets/img/graph_dynamic.gif)

A row is one line of text. What it is follows from its shape.

| Row | Meaning |
|---|---|
| `f(x) = ...`, `name = ...` | A line of the session, seen by every other row and view |
| `y = ...`, or an expression that reads `x` | The curve y over x |
| `x = ...` | A curve x over y |
| An expression that reads `t` | A parametric curve; it gives a point, such as `(cos(t), sin(t))` |
| `r = ...` or an expression that reads `theta` | A polar curve |
| An equation that reads `x` or `y` | The curve on which its sides are equal: `x^2 + y^2 = 4` |
| Inequalities that read `x` or `y` | The region in which all hold: `y < sin(x)`, `1 <= x^2 + y^2 < 4` |
| Inequalities joined by `and`, `or`, `not` | The region in which the condition holds |
| `segment(P, Q)`, `vector(P, Q)`, `vector(P)` | A segment or an arrow |
| `tangent(f, a)` | The tangent of y = f at x = a, with its slope |
| `area(f, a, b)` | The area between y = f and the x axis, with its integral |
| Any other expression | Evaluated once; a point or a list of points is drawn |

The boundary of a strict inequality is dashed. A curve over `t` or `theta` has its range under the row; an empty limit is nought or one turn in the unit of angles of the session. A name a statement row sets belongs to that row: the console is refused a change to it.

![A Smith chart as rows of the graph: circles of constant resistance are relations, arcs of constant reactance are parametric curves, and the shaded disc is a standing wave ratio below three.](assets/img/relations.png)

- **Sliders:** a row that sets a name to one number has a slider. Its play button moves the value back and forth, and waits for costly pictures. A name a row reads and nothing sets is offered such a row.
- **Navigation:** a left drag moves the view and the wheel zooms about the pointer. With independent axes Shift zooms x alone and Ctrl y alone. Either axis can be logarithmic, and the x axis can be ruled in fractions of pi.
- **Special points:** where pictures pass the axes, turn and cross each other a mark is drawn. A mark near the pointer is named with coordinates refined by a search: Brent's method for a passage, golden section for a turn, Newton's method for a crossing.
- **Readout and pins:** away from the marks the pointer reads the nearest picture. A click on a named point pins its label.
- **Probes:** a right press pins a probe to an abscissa or removes one; a left drag moves it. The first probe is the reference of the distances the panel states.
- **Inset:** the surroundings of the newest probe, or of the centre of the view, magnified two to a hundred times.

A curve is traced adaptively: intervals are halved for as long as the middle sample lies more than a quarter of a pixel off its chord. An interval still not flat at the deepest halving holds a jump or a pole, and the line is broken there instead of drawn across.

Relations are found on a lattice of five pixel cells by marching squares. What the lattice is too coarse for is lost: a loop smaller than a cell, or two branches inside one. A change of sign across a jump or a pole draws no curve.

The special points are read off the traced pictures, so what a picture does not show is not found. A costly row is drawn with fewer points over its whole stretch, and says so.

## Scene

![The modulus of a reflection coefficient over the impedance plane is coloured by its phase, ruled with level lines and cut by a plane at one.](assets/img/scene.png)
![Dynamic](assets/img/scene_dynamic.gif)

Rows are drawn objects only. Names are set in the console or on the graph, whose sliders stand above the rows here as well.

| Row | Meaning |
|---|---|
| `z = ...`, or an expression that reads `x` or `y` | The surface z = f(x, y) over the rectangle of the box |
| An expression that reads `u` or `v` | A surface over two parameters; it gives a point: `(cos(u), sin(u), v)` |
| `z = ...` that reads `r` or `theta` | A height in cylindrical coordinates |
| `r = ...` | A radius over `theta` and `z`, or over `theta` and `phi` when it reads `phi` |
| An equation that reads `x`, `y` or `z` | The surface on which its sides are equal: `x^2 + y^2 + z^2 = 4` |
| `plane(P, N)`, `plane(A, B, C)` | A plane through a point with a normal, or through three points |
| An expression that reads `t` | A curve of space, such as `(cos(t), sin(t), t / 5)` |
| `segment(P, Q)`, `vector(P, Q)`, `vector(P)` | A segment or an arrow |
| Any other expression | A point of space or a list of them, as marks or as a chain |

- **Looks:** a surface steps through its own colour, a colour by height and a colour by an expression of x, y and z. `hue(angle)` takes an angle around the hue circle, which shows a phase.
- **Level lines:** drawn where the height, or the painting expression, passes round levels; optionally projected onto the floor in the colour of the level.
- **Intersections:** a line where a plane passes a surface, and where two surfaces z = f(x, y) pass each other.
- **Box:** limits are expressions. The automatic z range covers the heights of the shown rows with outliers cut off, so a pole does not flatten the rest. With equal axes a unit is as long along every axis.
- **Camera:** a left drag turns, a right drag moves, the wheel zooms. The picture is a perspective or an orthographic projection, with standard views along the axes.
- **Reading:** the pointer reads the place where its ray first meets a surface.

An implicit surface is found on a lattice of eight to forty-eight cells a side, each cell cut into six tetrahedra. What is smaller than a cell is lost, and a change of sign across a pole gives a sheet like one across a root does.

Objects that are not opaque are drawn after the opaque ones and are not sorted among themselves. Two surfaces of other kinds than those named above are not searched for the line they share. The reading of the pointer is as exact as the mesh.

## Evaluation and threads

Console lines and the preview run on the thread that draws, inside their budgets. The pictures of the graph and the rows of the scene are evaluated on a pool of threads. A frame waits a few milliseconds for them and is drawn without those that are not finished. A costly row shows its previous picture meanwhile.

- **Snapshots:** a task owns a snapshot of the session and of the data sets, so it goes on while the session changes. Lists and sets are shared by the copy.
- **Batches:** samples that do not depend on each other are cut into chunks whose length follows from their number alone. A chunk has its share of the budget to itself, so a picture does not depend on the number of threads.
- **Cancellation:** a row that changes calls its task off. The task gives up before its next sample, and inside a sample wherever the budget is counted.
- **Budgets:** the samples of one picture share the budget of a line. A few probes tell what a sample costs, and a costly expression is sampled more coarsely over the whole stretch. A row evaluated once on the pool may spend sixteen times the budget of a line.
- **Programs:** an expression of plain numbers is compiled once into a program for a stack of complex numbers. A program gives the value the tree would give, or gives up; the tree then states the reason.
- **Fingerprints:** a row is evaluated again only when its text or something it reads from the session changed.

## Rendering and fonts

Vulkan renders the interface and the scene. A frame records queued texture copies, the scene pass, then one render pass with the base interface, application drawn areas and the popup layer. Each frame slot owns its command pool, fence and mapped buffers.

The scene has a render pass of its own with a colour and a sixteen bit depth attachment. Its target has twice the side of the area it is shown in and is sampled with a linear filter, which is the antialiasing of the scene. Lighting and colour mapping are done on the processor and arrive as vertex colours.

| Presentation preference | Selection |
|---|---|
| Auto with VSync | FIFO |
| Auto without VSync | Mailbox, then Immediate, then FIFO |
| FIFO, FIFO relaxed, Mailbox, Immediate | Explicit request |

An unsupported explicit mode follows the automatic fallback. The loop is paced in one of three ways. Without a limit, presentation alone holds it back. With a limit, the rest of the frame interval is slept. With a limit of nought a frame is drawn on demand: after input, while an animation runs, and at the next blink of a caret.

TrueType outlines are parsed locally and rasterised by signed area accumulation into a fixed glyph atlas. Font discovery searches the configured path, a `fonts` directory beside the executable, then Windows Fonts. Glyph origins and advances are snapped to framebuffer pixels.

Supported character maps are formats 0, 4, 6 and 12. A collection file selects its first face. CFF outlines, hinting programs, shaping and GPOS/GSUB are unsupported.

## Configuration and storage

Saving updates known keys in place. Unknown sections, unknown keys and comments are written back untouched. A malformed or out of range entry falls back to its default and is logged. The file is written on clean exit and by the Save button of the settings view.

| Section | Contents |
|---|---|
| `window` | Restored client size and maximised state |
| `render` | Validation, device selection, presentation, frame limit and buffer sizes |
| `font` | Interface and monospaced paths, atlas size and coverage gamma |
| `appearance` | Accent, scale, font size, metrics, animation and interaction |
| `notation` | Form, imaginary unit, digits and unit of angles |
| `data` | Reading convention, tolerances and comparison view |
| `interface` | Diagnostics, frame rate counter and settings page |
| `compute` | Wait per frame in milliseconds and thread count; nought uses every core |
| `graph`, `graph.N` | Axes, inset and panel; one section for every row |
| `scene`, `scene.N` | Box, projection and panel; one section for every row |

The console history, variables set in the console, loaded data sets, probes, pins and the place of the camera have process lifetime.

## Limits

| Quantity | Bound |
|---|---:|
| Line length | 1024 bytes |
| Nesting of parentheses, argument lists and exponents | 48 |
| Parameters of a defined function | 8 |
| Counted evaluations of a console line | 2,000,000 |
| Counted evaluations of a row evaluated once on the pool | 32,000,000 |
| Counted evaluations of a preview | 20,000 |
| Values of the index of one sum or product | 1,000,000 |
| Items of a list made by `range` or `seq` | 100,000 |
| Operations of one program | 4096 |
| Imported file | 64 MiB |
| Samples of one traced curve | 20,000 |
| Lattice points of one relation | 120,000 |
| Sampling grid of a surface | 16 to 192 cells a side |
| Probes / pinned points | 8 / 32 |
| Undo steps of a list / of a text line | 64 / 128 |

Recursion is bounded twice: every call of a session function spends one evaluation, and the depth of the machine stack is compared with 640 KiB.

## Verification

Embedded tests cover complex arithmetic and its branch cuts, dimensions, uncertainty propagation, the grammar, evaluation, the numerical methods, programs against the tree, import layouts, Touchstone parsing, comparison, curve tracing, relation surveys, special points, meshing, the thread pool, the INI model, text editing and the Vulkan ABI layouts. The tests create no window and no Vulkan device.

The error estimates are those of the methods and err on the large side. Uncertainties are first order and uncorrelated. Receive behaviour of real measurement files beyond the stated layouts is untested.

## License

This software is released under the Zero-Clause BSD (0BSD) License. Refer to the LICENSE file for details.