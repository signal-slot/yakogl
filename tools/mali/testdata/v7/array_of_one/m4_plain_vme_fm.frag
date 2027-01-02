precision highp float;
uniform mediump mat4 u[1];
uniform highp vec4 w;
void main() {
    vec4 r = vec4(0.0);
    vec4 v = w; v *= u[0]; r = vec4(v);
    gl_FragColor = r;
}
