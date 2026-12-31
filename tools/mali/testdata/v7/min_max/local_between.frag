precision highp float;
varying highp vec4 v_v;
uniform highp vec4 u;
uniform highp vec4 w;
void main() {
    float a = max(dot(v_v, u), 0.0);
    float b = min(a, 2.0);
    gl_FragColor = w * b + u * b;
}
