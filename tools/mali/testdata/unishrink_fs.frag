precision highp float;
uniform vec4 u_arr[6];
uniform vec4 u_after;
varying vec4 v_col;
void main() { gl_FragColor = v_col * u_after + u_arr[3]; }
