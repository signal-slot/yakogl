precision mediump float;
uniform mediump mat4 u[1];
uniform mediump mat4 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    vec4 a = w*2.0; r = a*u[0] + u[0]*a;
    gl_FragColor = r;
}
