precision mediump float;
struct T
{
    mediump sampler2D c;
    mediump sampler2D d[2];
};
struct S
{
    mediump samplerCube a;
    T t;
};
uniform mediump sampler2D s0;
uniform S u;
varying mediump vec4 v_coords;
void main (void)
{
    mediump vec4 c = texture2D(s0, v_coords.xw);
    c += texture2D(u.t.d[1], v_coords.xy);
    c += textureCube(u.a, v_coords.xyz);
    c += texture2D(u.t.c, v_coords.yx);
    c += texture2D(u.t.d[0], v_coords.wx);
    gl_FragColor = c;
}
