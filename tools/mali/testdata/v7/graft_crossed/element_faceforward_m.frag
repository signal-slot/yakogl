precision mediump float;
varying highp vec4 vh;
uniform highp mat3 m;
uniform highp vec4 u[4];
uniform highp vec3 w;
uniform highp float k;
uniform int n;
void main() { vec3 t = m * (u[n].xyz + vh.xyz); gl_FragColor = vec4(faceforward(w, t, vh.xyz), 1.0); }
