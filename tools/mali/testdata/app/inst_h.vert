attribute vec3 a_pos;
attribute vec3 a_n;
attribute vec2 a_uv;
attribute mat4 a_m;
attribute float a_id;
uniform mat4 vp;
uniform float t;
varying vec3 v_p;
varying vec3 v_n;
varying vec2 v_uv;
vec3 spin(vec3 axis, float angle, vec3 x) {
    vec3 along = axis * dot(axis, x);
    vec3 across = x - along;
    return along + across * cos(angle) + cross(axis, across) * sin(angle);
}
void main() {
    vec3 up = vec3(0.0, 1.0, 0.0);
    float angle = t + a_id * 0.7;
    vec4 p = a_m * vec4(spin(up, angle, a_pos), 1.0);
    v_p = p.xyz;
    v_n = (a_m * vec4(spin(up, angle, a_n), 0.0)).xyz;
    v_uv = a_uv;
    gl_Position = vp * p;
}
