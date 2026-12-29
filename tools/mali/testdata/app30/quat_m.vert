attribute vec3 a_pos;
attribute vec3 a_normal;
attribute vec4 a_turn;
attribute vec4 a_place;
uniform mat4 u_view_proj;
varying vec3 v_normal;
vec3 rotate(vec4 q, vec3 v) {
    vec3 t = 2.0 * cross(q.xyz, v);
    return v + q.w * t + cross(q.xyz, t);
}
void main() {
    v_normal = rotate(a_turn, a_normal);
    vec3 p = rotate(a_turn, a_pos * a_place.w) + a_place.xyz;
    gl_Position = u_view_proj * vec4(p, 1.0);
}
