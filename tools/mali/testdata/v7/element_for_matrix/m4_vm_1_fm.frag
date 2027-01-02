precision mediump float;
uniform mediump mat4 u[1];
uniform mediump mat4 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    r = w*u[0];
    gl_FragColor = r;
}
