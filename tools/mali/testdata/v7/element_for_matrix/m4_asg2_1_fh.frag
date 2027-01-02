precision highp float;
uniform highp mat4 u[1];
uniform highp mat4 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    vec4 a = w; a *= u[0]; a *= u[0]; r = a;
    gl_FragColor = r;
}
