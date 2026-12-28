precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(mix(v_h.xyz, ua.xyz, vec3(0.25)), 1.0); }
