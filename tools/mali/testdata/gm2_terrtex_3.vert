#version 100
/* plan #508 study-tex-terrain: vertex shader of gm2_terrtex_3, _4 and _5
 * (original reduction: a tangent frame and an eye vector from matrices, five
 * varyings written as glmark2 terrain vs 18bc writes them)
 * (tools/mali/deqp_ref.sh --instrument shim, Mesa 26.2.1; family TEX_MULTI,
 * docs/notes/mali-tilt-shift.md). */
uniform mat4 u_mv;
uniform mat4 u_nm;
uniform mat4 u_proj;
attribute vec3 a_pos;
attribute vec3 a_nrm;
attribute vec3 a_tan;
attribute vec2 a_uv;
varying vec3 v_t;
varying vec3 v_b;
varying vec3 v_n;
varying vec2 v_uv;
varying vec3 v_eye;
void main() {
    vec4 p = u_mv * vec4(a_pos, 1.0);
    v_eye = -p.xyz;
    v_n = normalize(vec3(u_nm * vec4(a_nrm, 1.0)));
    v_t = normalize(vec3(u_nm * vec4(a_tan, 1.0)));
    v_b = normalize(cross(v_n, v_t));
    v_uv = a_uv;
    gl_Position = u_proj * p;
}
