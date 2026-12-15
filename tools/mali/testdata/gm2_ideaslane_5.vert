#version 100
/* gm2_ideaslane: the vertex stage of the ideaslane pairs; it hands the
 * fragment stage an eye-space point (a vec4 whose w can be 0.0), a normal
 * and a view direction. */
attribute vec4 a_pos;
attribute vec3 a_nrm;
uniform mat4 u_mvp;
uniform mat4 u_mv;
varying vec4 v_eye;
varying vec3 v_nrm;
varying vec3 v_dir;
void main() {
    gl_Position = u_mvp * a_pos;
    v_eye = u_mv * a_pos;
    v_nrm = a_nrm;
    v_dir = -v_eye.xyz;
}
