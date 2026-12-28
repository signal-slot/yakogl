precision mediump float;
varying mediump vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(faceforward(v_h.xyz, vec3(0.0, 0.0, -1.0), ua.xyz), 1.0); }
