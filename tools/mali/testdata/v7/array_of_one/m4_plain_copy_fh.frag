precision highp float;
uniform highp mat4 u[1];
uniform highp vec4 w;
void main() {
    vec4 r = vec4(0.0);
    mat4 l = u[0]; r = vec4(l*w);
    gl_FragColor = r;
}
