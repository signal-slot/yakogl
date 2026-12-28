precision mediump float;
varying highp vec4 v_h;
uniform vec4 ua, ub;
void main() { if (dot(faceforward(v_h.xyz, ua.xyz, ub.xyz), v_h.xyz) > 0.0) { gl_FragColor = vec4(1.0); } else { gl_FragColor = vec4(v_h.xyz, 0.0); } }
