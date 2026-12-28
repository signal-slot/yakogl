precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = mix(vec4(0.04), ua, v_h.x); }
