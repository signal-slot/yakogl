#version 100
/* gm2_ideasspec: the vertex stage of the ideasspec pairs: an eye-space
 * point and a normal. */
attribute vec4 a_pos;
attribute vec3 a_nrm;
uniform mat4 u_mvp;
uniform mat4 u_mv;
varying vec4 v_eye;
varying vec3 v_nrm;
void main() {
    gl_Position = u_mvp * a_pos;
    v_eye = u_mv * a_pos;
    v_nrm = a_nrm;
}
