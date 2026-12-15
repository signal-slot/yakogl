const lowp mat3 in0 = mat3(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.2, -0.3, 1.0);
uniform lowp float u_in1;

void main (void)
{
    lowp mat3 res = in0 / u_in1;
    gl_FragColor = vec4(res[0]+res[1]+res[2], 1.0);
}
