#version 100
/* study-tex-bump (plan #508): vertex shader of the gm2_bumph cases, an
 * original reduction (tools/mali/drm_shim_ref.sh run, Mesa 26.2.1; family
 * TEX_MULTI, a highp coordinate beside a lit colour). */
attribute vec4 a_pos;
attribute vec2 a_uv;
attribute vec3 a_n;
attribute vec3 a_t;
attribute vec3 a_b;
varying vec2 v_uv;
varying vec3 v_n;
varying vec3 v_t;
varying vec3 v_b;
void main() {
    v_uv = a_uv;
    v_n = a_n;
    v_t = a_t;
    v_b = a_b;
    gl_Position = a_pos;
}
