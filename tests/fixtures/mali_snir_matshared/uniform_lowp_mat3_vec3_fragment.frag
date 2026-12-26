uniform lowp mat3 u_in0;
varying lowp vec3 v_coords;

void main (void)
{
    lowp vec3 res = u_in0 * v_coords;
    gl_FragColor = vec4(res, 1.0);
}
