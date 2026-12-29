attribute vec3 a_pos;
attribute vec3 a_normal;
attribute vec2 a_uv;
uniform mat4 u_viewProj;
uniform mat4 u_model;
uniform mat3 u_normalMat;
varying vec3 v_world;
varying vec3 v_normal;
varying vec2 v_uv;
void main() {
    vec4 w = u_model * vec4(a_pos, 1.0);
    v_world = w.xyz;
    v_normal = u_normalMat * a_normal;
    v_uv = a_uv;
    gl_Position = u_viewProj * w;
}
