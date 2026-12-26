uniform mediump mat2 u_in0;
varying mediump vec2 v_coords;

void main (void)
{
    mediump vec2 res = u_in0 * v_coords;
    gl_FragColor = vec4(res.x, res.y, res.x, 1.0);
}
