precision mediump float;
uniform mediump sampler2D u_a[2];
uniform mediump sampler2D u_b[2];
varying mediump vec2 v_coord;

void main (void)
{
    gl_FragColor = texture2D(u_a[0], v_coord) + texture2D(u_b[1], v_coord);
}
