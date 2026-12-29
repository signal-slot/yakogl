attribute vec3 a_pos;
attribute vec3 a_normal;
attribute vec2 a_uv;
uniform mat4 u_viewProj;
uniform mat4 u_model;
uniform mat4 u_lightMat;
varying vec4 v_shadow;
varying vec3 v_normal;
void main() {
    vec4 w = u_model * vec4(a_pos, 1.0);
    v_shadow = u_lightMat * w;
    v_normal = mat3(u_model[0].xyz, u_model[1].xyz, u_model[2].xyz) * a_normal;
    gl_Position = u_viewProj * w;
}
