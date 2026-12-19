#version 100
/* plan #508 study-tex-terrain: vertex shader of gm2_terrtex_1, _2 and _6 (original reduction)
 * (tools/mali/deqp_ref.sh --instrument shim, Mesa 26.2.1; family TEX_MULTI,
 * terrain's normal-from-height pass, docs/notes/mali-tilt-shift.md). */
attribute vec4 a_pos;
attribute vec2 a_uv;
varying vec2 v_uv;
void main() {
    v_uv = a_uv;
    gl_Position = a_pos;
}
