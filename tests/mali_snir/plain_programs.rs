// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali's shader NIR path (feature `mali-shader-nir`) on small programs
//! of our own with what an application's shaders do with constants, locals
//! and matrices, held to Mesa 26.2.1's words for the Mali-G310.
//!
//! The programs are in tools/mali/testdata/v7/<dir>/, with Mesa's words for
//! the G31, which src/shaderc/online/mali/snir/product_bifrost_tests.rs
//! reads. Their references for the G310 are
//! tools/mali/testdata/g310/<dir>/<name>.expect.json, each drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> <dir>/<name> --instrument shim`;
//! `<name>_h` is the program at highp, `<name>_m` at mediump.
use crate::mali_ref;

use std::path::Path;

/// Every program of `dir` is taken by the shader NIR path, and is Mesa's in
/// every region. So is `<name>.fs.nested`, where there is one: the same
/// program with a call inside the expression whose operand it writes
/// (product_bifrost_tests.rs `programs_are_mesa_s`).
fn programs_are_mesa_s(dir: &str) {
    use yakogl::shaderc::online::mali::snir::product;
    /* the compiler's scratch and record cache are process-wide */
    let _one = yakogl::shaderc::online::store::test_lock();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let (dir, refs) = (data.join("v7").join(dir), data.join("g310").join(dir));
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.unwrap().file_name().into_string().unwrap().strip_suffix(".vert").map(String::from))
        .collect();
    names.sort();
    assert!(!names.is_empty());
    let mut bad = String::new();
    let nested = |name: &String| dir.join(format!("{name}.fs.nested")).exists();
    let sources = names.iter().flat_map(|n| [Some((n, "frag")), nested(n).then_some((n, "fs.nested"))]);
    for (name, source) in sources.flatten() {
        let read = |ext: &str| std::fs::read_to_string(dir.join(format!("{name}.{ext}"))).unwrap();
        let r = mali_ref::Reference {
            name: name.clone(),
            vs: read("vert"),
            fs: read(source),
            json: std::fs::read_to_string(refs.join(format!("{name}.expect.json"))).unwrap(),
            uniform_values: true,
        };
        {
            let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
            let mut buf = vec![0u8; 16 << 20];
            let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
            let src = product::Sources { vs: r.vs.as_bytes(), fs: r.fs.as_bytes(), map: None };
            if let Err(e) = product::compile_program(src, &a) {
                bad += &format!("{name}.{source}: {e:?}\n");
                continue;
            }
        }
        match mali_ref::compile_pair(&r.vs, &r.fs) {
            Ok(pair) => {
                let d = mali_ref::differences(&r, &pair);
                if !d.is_empty() {
                    bad += &format!("{name}.{source}: {}\n", d.join("\n"));
                }
            }
            Err(e) => bad += &format!("{name}.{source}: {e}\n"),
        }
    }
    assert!(bad.is_empty(), "{bad}");
}

/// A matrix varying the vertex shader writes by column (`v_tbn[0] = t`, a
/// normal map's tangent space), by lane, on some paths and with a column
/// read back: one variable, whose columns are its elements.
#[test]
fn a_matrix_varying_written_by_column_is_one_variable() {
    programs_are_mesa_s("matout");
}

/// A local read once, in a statement with an assignment to the variable its
/// value is made of (`n + (h = w)`), with one to another block, or with none;
/// and one read in a `?:`'s condition, in its operand or beside it.
#[test]
fn a_local_is_grafted_unless_its_statement_assigns_what_it_reads() {
    programs_are_mesa_s("graftplace");
}

/// A call inside the coordinate of a projective look-up, which reads its
/// coordinate twice: the call is a statement before the look-up, made once.
#[test]
fn a_call_in_a_projective_coordinate_is_made_once() {
    programs_are_mesa_s("proj_call");
}

/// A mediump product of a vector with an element of a uniform matrix array
/// (a bone's matrix) or with a uniform structure's matrix, and products of
/// two precisions one in the other (issue #36712).
#[test]
fn a_product_of_a_matrix_element_is_mesa_s() {
    programs_are_mesa_s("element_product");
}

/// A local vector, read once, that is the left operand of a `v * m`, whose
/// right-hand side GLSL moves into the product: of a matrix variable, an
/// array's element and a structure's member.
#[test]
fn a_row_product_of_a_local_is_mesa_s() {
    programs_are_mesa_s("row_local");
}

/// A built-in's call or a look-up inside an argument that a built-in's body
/// reads twice (`length(max(d, 0.0))`, a rounded rectangle's distance): made
/// once, ahead of the statement.
#[test]
fn a_call_in_an_argument_read_twice_is_made_once() {
    programs_are_mesa_s("argcall");
}

/// An integer or bool constant several operations of a look-up's or a
/// built-in's argument read: `float(k - 4)` in an unrolled loop, `on == true`.
#[test]
fn integer_constants_in_an_argument_are_mesa_s() {
    programs_are_mesa_s("argint");
}

/// A bool vector that `not`, `equal`, `notEqual`, `any(not(..))` or
/// `all(not(..))` reads in mediump code (issue #36092), made from a float, a
/// comparison or a bool uniform.
#[test]
fn a_bool_argument_of_mediump_code_is_not_converted() {
    programs_are_mesa_s("boolargument");
}

/// GLSL ES 3.00's `mix(x, y, b)` of a bool or a bool vector, a select and
/// not an interpolation: `b` a comparison, a uniform, a constant, a local or
/// `not(..)` of a cast, `x` and `y` products, calls and constants, and one
/// `mix` inside another; `splat` and `splatarg`, a constant of equal lanes as
/// `b` or as `x` and `y`; `constant`, where all three are constants, is
/// evaluated by the front half (nir/glsl_const.rs).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn mix_of_a_bool_is_a_select() {
    programs_are_mesa_s("mixbool");
}

/// The vector of a matrix product: a swizzled variable, a constant, a
/// variable of the other precision, another product.
#[test]
fn vectors_of_matrix_products_are_mesa_s() {
    programs_are_mesa_s("matvec");
}

/// A matrix product in a branch of `?:`, or right of `&&` and `||`, is
/// made in that branch alone (`arm*`): grafted, read again after, in a
/// local, in a function's body, argument or `out` parameter, of a uniform
/// array's element, in nested branches, a loop and built-ins.
/// `armelement`, `armcolumn`: an element or a matrix's column at a run-
/// time index there. `if*`: a product in an `if`'s condition, or in a
/// bool local read by one, is assigned right before the `if`, after the
/// condition's built-ins and look-ups.
#[test]
fn a_matrix_product_in_a_branch_stays_in_it() {
    programs_are_mesa_s("branchmat");
}

/// A look-up in a branch of `?:`, or right of `&&` and `||`, is made in that
/// branch alone: every look-up of GLSL ES 1.00, with a varying, an
/// expression, a local or another look-up as its coordinate, in both
/// branches, in nested ones, in a loop, swizzled, multiplied and as a
/// built-in's or a function's argument. And a look-up whose coordinate is a
/// local assigned in another block (an `if`'s, a loop's, a `?:`'s).
/// `equal*`: constant arguments whose lanes are all equal. `and*`, `or*`
/// without a look-up: the left side of `>` is read after the call or the
/// built-in of the right side. `mat*`: a matrix product beside the look-up
/// in the branch, as its coordinate, in the other branch or in the condition.
#[test]
fn a_look_up_in_a_branch_stays_in_it() {
    programs_are_mesa_s("branchtex");
}

/// The six non-square matrix types of GLSL ES 3.00 as uniforms, array
/// elements (`arri`), structure members (`st`), attributes and varyings
/// (`io`), constants and locals: their products with a vector from both
/// sides and with each other, operations by column, constructors, and
/// columns and elements at constant and run-time indices.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn every_non_square_matrix_type_is_mesa_s() {
    programs_are_mesa_s("matrix_types");
}

/// `transpose` (`tr*`), `outerProduct` (`outer`, `op*`), `determinant`
/// (`det*`) and `inverse` (`inv*`) of GLSL ES 3.00. The second part of a
/// name is the argument (a uniform, a local, a member, an array's element,
/// a sum, a constructor, a constant, another call), the third the use: a
/// product from either side, a column, an element, a sum, an assignment
/// again, in an `if` or a loop.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn transpose_outer_product_determinant_and_inverse_are_mesa_s() {
    programs_are_mesa_s("matrix_function");
}

/// A matrix constructor of swizzled, negated and constant arguments.
#[test]
fn swizzles_and_constants_in_a_matrix_constructor_are_mesa_s() {
    programs_are_mesa_s("matlane");
}

/// An `in` matrix parameter of a GLSL ES 3.00 function: a uniform of each
/// matrix type passed in, one that is `const`, one the body writes
/// (`wrmat`), and a local passed in (`locmat`).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_matrix_parameter_is_mesa_s() {
    programs_are_mesa_s("es3_matrix_param");
}

/// Structure and array parameters of a GLSL ES 3.00 function: a light or a
/// material passed in, an element of a uniform array of lights in a loop,
/// at a constant or a run-time index (`loop`, `loopn`, `ustructdy`), an
/// `inout` accumulator (`acc*`, `hist`), `out` ones, and local arrays read
/// at a constant or a run-time index.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn es3_structure_and_array_parameters_are_mesa_s() {
    programs_are_mesa_s("es3_run_param");
}

/// An `in` argument of several slots whose value GLSL holds in a temporary
/// (a function's result, `a = b`, a constructor) while a later argument
/// writes the variable it was made from: an array (`arr`, `two`, `nest`,
/// `loop`), a structure (`str`, `asg`, `ctor`, `ctorret`) and a matrix
/// (`mat`), in ES 3.00 and ES 1.00 (`es1_*`). `late_*` pass the variable
/// itself, read before the later argument too: their words are Mesa's for
/// `T t = G; f(t, h());`, as for `f(G, h())` it reads the written value.
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_argument_is_read_before_a_later_one_writes_it() {
    programs_are_mesa_s("argtemp");
}

/// tools/mali/testdata/v7/arg_early: an argument that reads a variable which
/// a later argument writes, `f(a, g())` with a `g` that writes `a`: directly,
/// in a function `g` calls, through an `inout` parameter, or in an
/// assignment; and of an index. It is the value from before the write (GLSL
/// ES 1.00, section 6.1.1). Mesa reads the variable after it, so the words
/// are the ones it has for `T t = a; f(t, g());`.
///
/// Revert check: without `argument_is_early` (lower/index_order.rs) the
/// structures, arrays, matrices and the indexed element have the written
/// value. A float or a vector by name had the right one.
/// `a_var_h_m` and `m2_var_h_m` are refused on arch 7 when the temporary
/// (`variable_of`) takes the precision around the call instead of the
/// argument's.
#[test]
fn an_argument_a_later_one_writes_is_read_first() {
    programs_are_mesa_s("arg_early");
}

/// The same in GLSL ES 3.00 (tools/mali/testdata/v7/es3_arg_early).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_argument_a_later_one_writes_is_read_first() {
    programs_are_mesa_s("es3_arg_early");
}

/// tools/mali/testdata/v7/index_early: `a[i] = f()` with an `f` that writes
/// `i`, through a function it calls, an `inout` parameter or an assignment.
/// The element is the one of the index from before the write: the expression
/// on the left of an assignment is evaluated first (GLSL ES 1.00 and 3.00,
/// section 5.8). Mesa reads the index after it, so the words are the ones it
/// has for `int t = i; a[t] = f();`. `i_nowr_h` writes no index and keeps
/// its words.
///
/// Revert check: without the variable in `keep_indices`
/// (lower/index_order.rs) every other program writes the wrong element.
#[test]
fn an_index_the_right_side_writes_is_read_first() {
    programs_are_mesa_s("index_early");
}

/// The same in GLSL ES 3.00 (tools/mali/testdata/v7/es3_index_early).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_index_the_right_side_writes_is_read_first() {
    programs_are_mesa_s("es3_index_early");
}

/// tools/mali/testdata/v7/array_of_one: a uniform array of one element
/// (`plain`), one that is a structure's member (`member`) and an array of
/// one structure (`selem`), read at a constant index (`c`), at a loop's
/// (`l`, `l2`) and at a run-time one (`r`), in the fragment shader (`f`) and
/// the vertex shader (`v`): an array like any other. glmark2's terrain
/// declares its lights so (issue #38381).
#[test]
fn a_uniform_array_of_one_element_is_an_array() {
    programs_are_mesa_s("array_of_one");
}

/// The same in GLSL ES 3.00 (tools/mali/testdata/v7/es3_array_of_one).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_es3_uniform_array_of_one_element_is_an_array() {
    programs_are_mesa_s("es3_array_of_one");
}

/// tools/mali/testdata/v7/element_for_matrix: an element of a uniform array of
/// matrices (`1`: of one element, `2`: of two) where a matrix variable can
/// stand: `v * u[0]`, `u[0] * v`, both, a compound assignment, a copy to a
/// local, a product of two matrices, an operation with a scalar, a
/// constructor and `matrixCompMult` (issue #38381).
#[test]
fn an_element_of_a_matrix_array_stands_where_a_matrix_does() {
    programs_are_mesa_s("element_for_matrix");
}

/// tools/mali/testdata/v7/es3_member_for_matrix: `matN(s.m[1])` and
/// `matN(s[1].m[1])`, an element of a matrix array that is a structure's
/// member, made a matrix of its own or another size: no variable of its own,
/// so it is no matrix's place (issue #38381).
#[cfg(not(feature = "report-es2"))] // compiles GLSL ES 3.00, which a report-es2 build refuses (pp.rs out_of_scope)
#[test]
fn an_element_of_a_member_s_matrix_array_is_converted() {
    programs_are_mesa_s("es3_member_for_matrix");
}

/// A matrix constructor of computed arguments, and a function that returns
/// one.
#[test]
fn computed_arguments_of_a_matrix_constructor_are_mesa_s() {
    programs_are_mesa_s("matarg");
}

/// A local GLSL grafts into a matrix product's vector or a matrix
/// constructor's argument (normal mapping's `normalize(tbn * n)`).
#[test]
fn grafts_into_matrix_products_are_mesa_s() {
    programs_are_mesa_s("matgraft");
}

/// A local that goes into a matrix product's vector or a constructor's
/// argument, beside a part of the same statement that writes what its value
/// is made of, writes something else or ends the block.
#[test]
fn a_graft_into_a_matrix_waits_for_its_statement() {
    programs_are_mesa_s("graftkill");
}

/// A matrix local assigned a constructor of constants, highp and mediump.
#[test]
fn a_matrix_local_of_constants_is_mesa_s() {
    programs_are_mesa_s("matconst");
}

/// A matrix constructor with a constant among its arguments: the matrix is
/// highp whatever the others are.
#[test]
fn constants_among_a_matrix_constructor_s_arguments_are_mesa_s() {
    programs_are_mesa_s("matzero");
}

/// A vector and a scalar that is another operation, `c * (1.0 + k)`, then a
/// constant: reassociate_constant's walk ends at the scalar.
#[test]
fn a_scalar_of_another_operation_ends_the_walk_of_constants() {
    programs_are_mesa_s("scalarop");
}

/// A matrix a constructor makes of computed values, or a function returns,
/// times a vector in the same expression.
#[test]
fn constructed_and_returned_matrices_in_a_product_are_mesa_s() {
    programs_are_mesa_s("matoperand");
}

/// A constant expression with a matrix constructor in it, in a `const`, a
/// global, a local's initializer or an expression, and a constant matrix
/// times a varying.
#[test]
fn constant_matrix_expressions_are_mesa_s() {
    programs_are_mesa_s("constmat");
}

/// A matrix product inside a built-in's argument that the body reads twice or
/// in an `if`, written there or through a local (`t = m * v; length(max(t, 0.0))`,
/// `dot(faceforward(m * v, e, i), e)`): each copy reads the product where the
/// copy is, also in the statement of a call made ahead.
///
/// A constant or a uniform times such a local, in a second local (`t = m * v;
/// q = 0.3 * t; distance(h, q)`): the constant is ahead of the product's read.
#[test]
fn a_product_an_argument_copies_is_read_where_the_copy_is() {
    programs_are_mesa_s("productread");
}

/// A function whose parameter is the vector of a matrix product (`vec2 rot(vec2 p, float
/// a) { return mat2(cos(a), sin(a), -sin(a), cos(a)) * p; }`), the matrix written there,
/// a constant, a uniform, a parameter or another function's; called once and twice, in
/// its own argument and in a loop; a product of a literal equal to a constant argument (`eqlit*`).
#[test]
fn a_matrix_product_of_a_parameter_is_mesa_s() {
    programs_are_mesa_s("helperproduct");
}

/// tools/mali/testdata/v7/uniform_overlap: two loads of the uniform block
/// that share words, in branches, loops and a vertex shader (fau.rs
/// `push_ubo`).
#[test]
fn loads_that_share_uniform_words_are_mesa_s() {
    programs_are_mesa_s("uniform_overlap");
}

/// tools/mali/testdata/v7/min_max: mins, maxes and clamps in each other,
/// which GLSL's `do_minmax_prune` and its saturate rules shorten
/// (from_ir/minmax.rs).
#[test]
fn nested_mins_and_maxes_are_mesa_s() {
    programs_are_mesa_s("min_max");
}

/// tools/mali/testdata/v7/saturate_ours: a value between 0.0 or 1.0 and a
/// vector constant with a lane out of [0, 1], which Mesa 26.2.1 makes a
/// saturate that changes the lane's value (from_ir/minmax.rs). Ours keeps the
/// min and the max: its fragment words are g310/saturate_ours/`<name>.fs.ours`,
/// the vertex words are Mesa's.
#[test]
fn a_limit_a_saturate_does_not_reach_keeps_its_min_and_max() {
    let _one = yakogl::shaderc::online::store::test_lock();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    for n in ["negative_lane", "large_lane", "constant_first", "through_a_local"] {
        let read = |f: String| std::fs::read_to_string(data.join(&f)).unwrap_or_else(|e| panic!("{f}: {e}"));
        let r = mali_ref::Reference {
            name: n.into(),
            vs: read(format!("v7/saturate_ours/{n}.vert")),
            fs: read(format!("v7/saturate_ours/{n}.frag")),
            json: read(format!("g310/saturate_ours/{n}.expect.json")),
            uniform_values: true,
        };
        let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{n}: {e}"));
        let d = mali_ref::differences(&r, &pair);
        assert!(!d.is_empty(), "{n}: Mesa's saturate");
        assert!(d.iter().all(|d| mali_ref::stage_of_difference(d) == "fs"), "{n}: {}", d.join("\n"));
        let words: Vec<String> = pair.fs.code.iter().map(|w| format!("{w:016x}")).collect();
        let ours = read(format!("g310/saturate_ours/{n}.fs.ours"));
        assert_eq!(words, ours.split_whitespace().collect::<Vec<_>>(), "{n}: our fragment words");
    }
}

/// A constant argument swizzled from past x beside an equal literal of the body or of the
/// caller (`f(vec4(a, b, c, d).zyx) + vec4(a, b, c, d)`): the parameter's read has the
/// argument's lanes and the literal its own. Then every kind of reader of a constant argument
/// (a `?:`, a comparison, one lane into several, a further call, a divisor) and a returned literal.
#[test]
fn a_literal_equal_to_an_argument_is_mesa_s() {
    programs_are_mesa_s("constargument");
}

/// `vec4(k, v)` with a whole mediump varying after a highp value, in the
/// last lanes and in the middle, written there, in a local, a built-in's
/// argument and a condition: the varying is a bare dereference, as in
/// `vec4(v, k)`, and is converted once (nir/from_ir/precision.rs
/// `swizzled_rhs_read`; refused without that).
#[test]
fn a_varying_in_the_later_lanes_of_a_constructor_is_mesa_s() {
    programs_are_mesa_s("ctor_varying");
}
