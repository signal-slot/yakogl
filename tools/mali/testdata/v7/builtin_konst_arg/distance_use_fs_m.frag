precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(0.5 * distance(v_h.xyz, vec3(0.5)) + 0.25); }
