precision mediump float;
varying vec4 x;
void main(void)
{
    vec4 w = max(0.5 - vec4(dot(x.xy, x.xy), dot(x.yz, x.yz), dot(x.zw, x.zw), dot(x.wx, x.wx)), 0.0);
    w = w * w;
    gl_FragColor = vec4(dot(w * w, x));
}
