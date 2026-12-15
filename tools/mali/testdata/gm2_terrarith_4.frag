precision mediump float;
varying vec4 x;
void main(void)
{
    vec3 e = step(x.zxy, x.xyz);
    vec3 o = 1.0 - e;
    gl_FragColor = vec4(min(e, o.yzx) + max(e, o.yzx), x.w);
}
