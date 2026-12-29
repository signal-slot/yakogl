attribute vec3 a_pos;
attribute vec3 a_normal;
attribute vec2 a_uv;
uniform mat4 u_mvp;
uniform mat4 u_model;
uniform mat3 u_normal;
varying vec3 v_pos;
varying vec3 v_normal;
varying vec2 v_uv;
void main() {
    v_pos = vec3(u_model * vec4(a_pos, 1.0));
    v_normal = u_normal * a_normal;
    v_uv = a_uv;
    gl_Position = u_mvp * vec4(a_pos, 1.0);
}
