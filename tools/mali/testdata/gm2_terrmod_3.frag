precision mediump float;
uniform float u_y;
varying vec4 x;
void main(void)
{
    float f = mod(x.w, u_y);
    vec2 g = mod(x.xy, x.zw);
    gl_FragColor = vec4(g, f, 1.0);
}
