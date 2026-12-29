attribute vec3 a_pos;
attribute vec3 a_normal;
attribute vec4 a_tangent;
attribute vec2 a_uv;
uniform mat4 u_mvp;
uniform vec3 u_eye;
varying vec3 v_view;
varying vec2 v_uv;
void main() {
    vec3 b = cross(a_normal, a_tangent.xyz) * a_tangent.w;
    vec3 v = u_eye - a_pos;
    v_view = vec3(dot(v, a_tangent.xyz), dot(v, b), dot(v, a_normal));
    v_uv = a_uv;
    gl_Position = u_mvp * vec4(a_pos, 1.0);
}
