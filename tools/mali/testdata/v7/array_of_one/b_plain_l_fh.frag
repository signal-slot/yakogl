precision highp float;
uniform bool u[1];
uniform highp vec4 w;
uniform float k;
uniform int n;
void main() {
    vec4 r = vec4(0.0);
    for (int i = 0; i < 1; i++) r += vec4(u[i]?1.0:0.5);
    gl_FragColor = r;
}
