precision mediump float;
varying vec4 x;
void main(void)
{
    vec4 q = floor(x) * 2.0 + 1.0;
    vec4 r = -step(x.wzyx, vec4(0.0));
    gl_FragColor = x.xzyw + q.xzyw * r.xxyy;
}
