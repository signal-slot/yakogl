varying mediump vec4 v_coords;
uniform highp float uf_third;
uniform highp float uf_one;

void main()
{
    mediump vec4 coords = v_coords;
    mediump vec4 res = coords;
	highp float ndx = 0.05;
    while (ndx < uf_one)
    {
        res = res.yzwx;
		ndx += uf_third;
    }
    gl_FragColor = vec4(res.rgb, 1.0);
}
