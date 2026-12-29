precision mediump float;
varying highp vec4 v_h;
uniform vec4 ua, ub;
void main() { gl_FragColor = vec4(cross(faceforward(v_h.xyz, ua.xyz, ub.xyz), faceforward(ua.xyz, v_h.xyz, ub.xyz)), 0.5); }
