precision highp float;
varying highp vec4 v;
uniform sampler2D s;
float half_() {
    return 0.5;
}
void main() {
    gl_FragColor = v;
    if (texture2D(s, vec2(1.0)).w > normalize(vec4(half_())).x) gl_FragColor = v.yxzw;
}
