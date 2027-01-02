precision highp float;
uniform highp mat4 u[1];
uniform highp mat4 q;
uniform highp vec4 w;
uniform highp float k;
void main() {
    vec4 r = vec4(0.0);
    mat4 l = u[0]; r = w*l;
    gl_FragColor = r;
}
