attribute vec3 a_pos;
attribute vec3 a_normal;
attribute vec3 a_pos1;
attribute vec3 a_normal1;
attribute vec3 a_pos2;
attribute vec3 a_normal2;
uniform float u_weights[2];
uniform mat4 u_mvp;
uniform mat3 u_normalMat;
varying vec3 v_normal;
void main() {
    float rest = 1.0 - u_weights[0] - u_weights[1];
    vec3 p = a_pos * rest + a_pos1 * u_weights[0] + a_pos2 * u_weights[1];
    vec3 n = a_normal * rest + a_normal1 * u_weights[0] + a_normal2 * u_weights[1];
    v_normal = normalize(u_normalMat * n);
    gl_Position = u_mvp * vec4(p, 1.0);
}
