#version 100
/* gm2_ideasmates_1: glmark2 ideas fs 1aca's specular sum without its
 * early-return chain: three lamps of 1aca's constants in its order, a loop
 * with a constant bound, each pow term times the lamp's constant vec4.
 * Lamp 1's (0.3, 0.3, 0.5, 1.0) shrinks to (0.3, 0.5, 1.0): its z and w
 * products are two lanes; lamp 2's (0.2, 1.0) keeps z and w one pair. */
precision mediump float;
varying vec4 v_eye;
varying vec3 v_nrm;
varying vec3 v_dir;
uniform vec4 u_lpa;
uniform vec4 u_lpb;
uniform vec4 u_lpc;
void main() {
    vec4 lamp[3];
    vec4 spc[3];
    lamp[0] = u_lpa;
    lamp[1] = u_lpb;
    lamp[2] = u_lpc;
    spc[0] = vec4(1.0, 1.0, 1.0, 1.0);
    spc[1] = vec4(0.3, 0.3, 0.5, 1.0);
    spc[2] = vec4(0.2, 0.2, 0.2, 1.0);
    vec3 n = normalize(v_nrm);
    vec4 ssum = vec4(0.0);
    for (int i = 0; i < 3; i++) {
        vec3 l = normalize(lamp[i].xyz - v_eye.xyz);
        vec3 r = reflect(-l, n);
        ssum += pow(max(0.0, dot(r, v_dir)), 20.0) * spc[i];
    }
    gl_FragColor = ssum;
}
