attribute vec3 a_pos;
attribute vec3 a_tangent;
attribute vec2 a_uv;
uniform mat4 u_mvp;
uniform mat4 u_model;
varying vec3 v_pos;
varying vec3 v_tangent;
varying vec2 v_uv;
void main() {
    v_pos = (u_model * vec4(a_pos, 1.0)).xyz;
    v_tangent = (u_model * vec4(a_tangent, 0.0)).xyz;
    v_uv = a_uv;
    gl_Position = u_mvp * vec4(a_pos, 1.0);
}
