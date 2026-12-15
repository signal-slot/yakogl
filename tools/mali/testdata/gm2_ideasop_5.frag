#version 100
/* study-op-ideas: the difference of two divided homogeneous points, a
 * uniform's and a varying's, alone: the fp16 reciprocal of a run-time w. */
precision mediump float;
uniform vec4 u_q;
varying vec4 v_p;
void main() {
    gl_FragColor = vec4(u_q.xyz / u_q.w - v_p.xyz / v_p.w, 1.0);
}
