precision mediump float;
varying mediump vec2 v2;
varying highp vec4 vh;
void main() {
    gl_FragColor = vec4(vh.xy, v2);
}
