#version 100
/* A branch on one lane of a mediump varying (plan #367 proto-varying-branch): `if (v_uv.x > 0.5)` scales the pair.
 * Mesa flattens the `if` (nir_opt_peephole_select) to a select of the pair on the lane's compare, read through the
 * converted pair's low half, and moves the compare after the product (nir_move_comparisons). */
precision mediump float;
varying vec2 v_uv;
void main() {
    vec2 c = v_uv;
    if (v_uv.x > 0.5) {
        c = c * 0.5;
    }
    gl_FragColor = vec4(c, 0.0, 1.0);
}
