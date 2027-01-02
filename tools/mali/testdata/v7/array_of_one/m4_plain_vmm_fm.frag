precision highp float;
uniform mediump mat4 u[1];
uniform highp vec4 w;
void main() {
    vec4 r = vec4(0.0);
    r = vec4((w*u[0])*u[0]);
    gl_FragColor = r;
}
